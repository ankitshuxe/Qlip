@echo off
echo Starting Qlip Web Server...
echo Your browser should open automatically. If it doesn't, go to http://127.0.0.1:5000
echo Please do not close this black window!
echo.
start http://127.0.0.1:5000
.\venv\Scripts\python.exe app.py
pause
