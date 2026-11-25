@echo off
setlocal

cd /d "%~dp0"

where javac >nul 2>nul
if errorlevel 1 (
    echo javac not found on PATH. Install a JDK and try again.
    exit /b 1
)

if not exist build mkdir build
if not exist cache mkdir cache

dir /s /b com\*.java > build\sources.txt
javac -d build -encoding UTF-8 @build\sources.txt
if errorlevel 1 exit /b 1

rem args: node-id, port-offset, lowmem/highmem, free/members, storeid
java -cp build com.jagex.runescape.Client 10 0 lowmem free 0

endlocal
