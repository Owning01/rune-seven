@echo off
mkdir C:\runew7 2>nul
copy /Y "%~dp0win7-verify.exe" C:\runew7\win7-verify.exe > C:\runew7\install.log 2>&1
copy /Y "%~dp0win7-guest-mcp.exe" C:\runew7\win7-guest-mcp.exe >> C:\runew7\install.log 2>&1
netsh advfirewall firewall add rule name="Win7GuestMCP" dir=in action=allow protocol=TCP localport=18765 >> C:\runew7\install.log 2>&1
start "Win7GuestMCP" /MIN C:\runew7\win7-guest-mcp.exe --port 18765
echo INSTALLED_OK >> C:\runew7\install.log
exit /b 0
