import os
import uuid
import threading
import time
import re
from flask import Flask, request, jsonify, render_template, send_file
from flask_sqlalchemy import SQLAlchemy
from flask_login import LoginManager, UserMixin, login_user, login_required, logout_user, current_user
from werkzeug.security import generate_password_hash, check_password_hash
import yt_dlp
from yt_dlp.networking.impersonate import ImpersonateTarget

app = Flask(__name__)
from flask import send_from_directory

@app.route('/assets/<path:filename>')
def serve_assets(filename):
    return send_from_directory('assets', filename)

app.config['SECRET_KEY'] = 'super-secret-qlip-key'
app.config['SQLALCHEMY_DATABASE_URI'] = 'sqlite:///users.db'
app.config['SQLALCHEMY_TRACK_MODIFICATIONS'] = False

db = SQLAlchemy(app)
login_manager = LoginManager()
login_manager.init_app(app)
login_manager.login_view = 'index'

class User(UserMixin, db.Model):
    id = db.Column(db.Integer, primary_key=True)
    email = db.Column(db.String(150), unique=True, nullable=False)
    password_hash = db.Column(db.String(150), nullable=True) # Nullable for OAuth users
    tier = db.Column(db.String(50), default='Basic')

@login_manager.user_loader
def load_user(user_id):
    return User.query.get(int(user_id))

with app.app_context():
    db.create_all()

DOWNLOAD_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'downloads')

if not os.path.exists(DOWNLOAD_DIR):
    os.makedirs(DOWNLOAD_DIR)

# In-memory store for download progress and status
# format: { file_id: {'status': 'downloading', 'percent': 0, 'eta': 'Unknown', 'filename': None, 'error': None} }
download_tasks = {}

def cleanup_old_files():
    while True:
        try:
            now = time.time()
            for filename in os.listdir(DOWNLOAD_DIR):
                file_path = os.path.join(DOWNLOAD_DIR, filename)
                if os.path.isfile(file_path):
                    if now - os.path.getmtime(file_path) > 3600:
                        os.remove(file_path)
        except Exception as e:
            pass
        time.sleep(600)

threading.Thread(target=cleanup_old_files, daemon=True).start()

def clean_ansi(text):
    """Remove ANSI color codes that yt-dlp embeds in its terminal output/errors"""
    ansi_escape = re.compile(r'\x1B(?:[@-Z\\-_]|\[[0-?]*[ -/]*[@-~])')
    return ansi_escape.sub('', str(text))

@app.route('/')
def index():
    return render_template('index.html')

@app.route('/terms')
def terms():
    return render_template('terms.html')

@app.route('/privacy')
def privacy():
    return render_template('privacy.html')


@app.route('/api/auth/register', methods=['POST'])
def register():
    data = request.json
    email = data.get('email')
    password = data.get('password')
    if User.query.filter_by(email=email).first():
        return jsonify({'error': 'Email already registered'}), 400
    
    new_user = User(
        email=email, 
        password_hash=generate_password_hash(password, method='pbkdf2:sha256')
    )
    db.session.add(new_user)
    db.session.commit()
    login_user(new_user)
    return jsonify({'success': True, 'tier': new_user.tier})

@app.route('/api/auth/login', methods=['POST'])
def login():
    data = request.json
    email = data.get('email')
    password = data.get('password')
    user = User.query.filter_by(email=email).first()
    
    if user and user.password_hash and check_password_hash(user.password_hash, password):
        login_user(user, remember=True)
        return jsonify({'success': True, 'tier': user.tier})
    
    return jsonify({'error': 'Invalid email or password'}), 401

@app.route('/api/auth/google', methods=['POST'])
def google_auth():
    # In a real app, you would verify a Google JWT token here.
    # We are simulating a successful Google OAuth callback.
    email = request.json.get('email', 'google_user@gmail.com')
    user = User.query.filter_by(email=email).first()
    
    if not user:
        user = User(email=email, password_hash=None)
        db.session.add(user)
        db.session.commit()
        
    login_user(user, remember=True)
    return jsonify({'success': True, 'tier': user.tier})

@app.route('/api/auth/logout', methods=['POST'])
@login_required
def logout():
    logout_user()
    return jsonify({'success': True})

@app.route('/api/auth/me', methods=['GET'])
def me():
    if current_user.is_authenticated:
        return jsonify({'authenticated': True, 'email': current_user.email, 'tier': current_user.tier})
    return jsonify({'authenticated': False})

@app.route('/api/auth/upgrade', methods=['POST'])
@login_required
def upgrade():
    current_user.tier = 'Pro'
    db.session.commit()
    return jsonify({'success': True, 'tier': current_user.tier})

@app.route('/api/fetch', methods=['POST'])
def fetch_info():
    data = request.json
    url = data.get('url')
    if not url:
        return jsonify({'error': 'URL is required'}), 400

    ydl_opts = {
        'quiet': True,
        'no_warnings': True,
        'skip_download': True,
        'impersonate': ImpersonateTarget(client='chrome'), # Helps bypass Cloudflare for Kick
        'extractor_args': {'youtube': ['player_client=android']}, # Bypass YouTube bot checks
    }
    
    try:
        with yt_dlp.YoutubeDL(ydl_opts) as ydl:
            info_dict = ydl.extract_info(url, download=False)
            
        title = info_dict.get('title', 'Unknown Title')
        duration = info_dict.get('duration', 0)
        thumbnail = info_dict.get('thumbnail', '')
        formats = info_dict.get('formats', [])
        
        heights = sorted({f.get('height') for f in formats if isinstance(f.get('height'), int) and f.get('height') >= 240}, reverse=True)
        quality_options = ["Best"] + [f"{h}p" for h in heights] + ["Audio (MP3)"]

        return jsonify({
            'title': title,
            'duration': duration,
            'thumbnail': thumbnail,
            'qualities': quality_options
        })
    except Exception as e:
        error_msg = clean_ansi(str(e))
        return jsonify({'error': error_msg}), 500

def parse_time_to_seconds(time_str):
    try:
        return sum(x * int(t) for x, t in zip([1, 60, 3600], reversed(time_str.strip().split(':'))))
    except:
        return None

def download_worker(file_id, url, ydl_opts, ext="mp4"):
    try:
        with yt_dlp.YoutubeDL(ydl_opts) as ydl:
            info = ydl.extract_info(url, download=True)
            title = info.get('title', '')
            clean_title = re.sub(r'[^\w\s-]', '', title).strip() or "downloaded_media"
            
            download_tasks[file_id]['filename'] = f"{clean_title}.{ext}"
            download_tasks[file_id]['status'] = 'finished'
            download_tasks[file_id]['percent'] = 100
    except Exception as e:
        download_tasks[file_id]['status'] = 'error'
        download_tasks[file_id]['error'] = clean_ansi(str(e))

@app.route('/api/download', methods=['POST'])
def start_download():
    data = request.json
    url = data.get('url')
    mode = data.get('mode', 'full')
    start_time_str = data.get('start_time', '')
    end_time_str = data.get('end_time', '')
    quality = data.get('quality', 'Best')

    if not url:
        return jsonify({'error': 'URL is required'}), 400

    start_sec = None
    end_sec = None
    
    if mode == "clip":
        if not current_user.is_authenticated or current_user.tier != 'Pro':
            return jsonify({'error': 'Precise clipping is a Pro exclusive feature. Please upgrade your account.'}), 403

        start_sec = parse_time_to_seconds(start_time_str)
        end_sec = parse_time_to_seconds(end_time_str)
        if start_sec is None or end_sec is None or start_sec >= end_sec:
            return jsonify({'error': 'Invalid Start and End times. Ensure format is HH:MM:SS and Start Time < End Time.'}), 400

    ext = "mp4"
    if quality == "Best":
        if not current_user.is_authenticated or current_user.tier != 'Pro':
            return jsonify({'error': 'Uncapped "Best" Quality is a Pro feature.'}), 403
        format_str = "bestvideo+bestaudio/best"
    elif quality == "Audio (MP3)":
        if not current_user.is_authenticated or current_user.tier != 'Pro':
            return jsonify({'error': 'MP3 Extraction is a Pro feature.'}), 403
        format_str = "bestaudio/best"
        ext = "mp3"
    else:
        h = quality.replace("p", "")
        if int(h) > 720 and (not current_user.is_authenticated or current_user.tier != 'Pro'):
            return jsonify({'error': f'{h}p resolution is a Pro feature. Free users are limited to 720p Max.'}), 403
        format_str = f"bestvideo[height<={h}]+bestaudio/best[height<={h}]/best"

    file_id = str(uuid.uuid4())
    output_template = os.path.join(DOWNLOAD_DIR, f"{file_id}.%(ext)s")
    
    download_tasks[file_id] = {
        'status': 'starting',
        'percent': 0,
        'eta': 'Unknown',
        'percent_str': '0%',
        'filename': None,
        'error': None
    }

    def progress_hook(d):
        if d['status'] == 'downloading':
            total = d.get('total_bytes') or d.get('total_bytes_estimate')
            downloaded = d.get('downloaded_bytes', 0)
            if total:
                percent = (downloaded / total) * 100
                download_tasks[file_id]['percent'] = percent
            
            download_tasks[file_id]['status'] = 'downloading'
            download_tasks[file_id]['percent_str'] = clean_ansi(d.get('_percent_str', '0%'))
            download_tasks[file_id]['eta'] = clean_ansi(d.get('_eta_str', 'Unknown'))
            
        elif d['status'] == 'finished':
            download_tasks[file_id]['status'] = 'processing'

    ydl_opts = {
        'format': format_str,
        'outtmpl': output_template,
        'quiet': True,
        'no_warnings': True,
        'progress_hooks': [progress_hook],
        'impersonate': ImpersonateTarget(client='chrome'), # Cloudflare bypass
        'extractor_args': {'youtube': ['player_client=android']}, # Bypass YouTube bot checks
    }

    if ext == "mp4":
        ydl_opts['merge_output_format'] = 'mp4'
    else:
        ydl_opts['postprocessors'] = [{
            'key': 'FFmpegExtractAudio',
            'preferredcodec': 'mp3',
            'preferredquality': '192',
        }]

    if mode == "clip":
        def get_ranges(info_dict, ydl):
            return [(start_sec, end_sec)]
        ydl_opts['download_ranges'] = get_ranges
        ydl_opts['force_keyframes_at_cuts'] = True

    # Start download in a background thread
    threading.Thread(target=download_worker, args=(file_id, url, ydl_opts, ext), daemon=True).start()

    return jsonify({
        'success': True,
        'file_id': file_id
    })

@app.route('/api/progress/<file_id>')
def get_progress(file_id):
    if file_id not in download_tasks:
        return jsonify({'error': 'Not found'}), 404
    return jsonify(download_tasks[file_id])

@app.route('/download/<file_id>')
def download_file(file_id):
    task = download_tasks.get(file_id, {})
    filename = request.args.get('name') or task.get('filename') or 'video.mp4'
    ext = filename.split('.')[-1]
    
    file_path = os.path.join(DOWNLOAD_DIR, f"{file_id}.{ext}")
    if not os.path.exists(file_path):
        return "File not found", 404
        
    return send_file(file_path, as_attachment=True, download_name=filename)

if __name__ == '__main__':
    # Use host='0.0.0.0' to allow access from other devices on your local network
    app.run(host='0.0.0.0', port=5000, debug=True)
