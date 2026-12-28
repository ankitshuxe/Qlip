Qlip v0.1.0 - Windows Installer Package
========================================

HOW TO INSTALL:
1. Extract this entire ZIP folder somewhere on your PC.
2. Double-click  install.bat
   - It checks if yt-dlp and ffmpeg are installed.
   - If anything is missing, it installs it automatically for you.
   - It installs qlip.exe and adds it to your Windows PATH.
3. Open a NEW Command Prompt window and type:
     qlip

MAIN COMMANDS:
  qlip                           Easy interactive menu (no flags needed)
  qlip get <URL>                 Download video, audio (-q mp3), or live stream
  qlip clip <URL> -r 0:10-0:30   Clip a segment (saves to your Clips folder)
  qlip thumb <URL>               Download highest-quality thumbnail
  qlip settings                  Pick Downloads & Clips folders visually

HOW TO UNINSTALL:
  Double-click  uninstall.bat
