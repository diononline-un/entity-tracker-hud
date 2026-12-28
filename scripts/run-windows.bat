@echo off
setlocal
cd /d "%~dp0"

if exist "..\dbd_overlay\__init__.py" cd /d "%~dp0.."

where py >nul 2>nul
if %errorlevel% neq 0 (
    echo Python 3.11+ was not found.
    echo Tip: Download the standalone EntityTrackerHUD-x64.msi installer from GitHub Releases (no Python needed),
    echo or install Python 3.12 via: winget install Python.Python.3.12
    pause
    exit /b 1
)

if /i "%~1"=="--repair" (
    echo Repairing Entity Tracker HUD virtual environment...
    if exist ".venv" rmdir /s /q ".venv"
    shift
)

if not exist ".venv\Scripts\pythonw.exe" (
    echo Setting up Entity Tracker HUD virtual environment...
    py -3 -m venv .venv
    ".venv\Scripts\python.exe" -m pip install --upgrade pip
    ".venv\Scripts\python.exe" -m pip install ".[windows]"
) else (
    ".venv\Scripts\python.exe" -c "import cairo, mss, keyring, PIL" >nul 2>nul
    if %errorlevel% neq 0 (
        echo Updating Entity Tracker HUD dependencies...
        ".venv\Scripts\python.exe" -m pip install --quiet ".[windows]"
    )
)

start "" ".venv\Scripts\pythonw.exe" -m dbd_overlay %*
