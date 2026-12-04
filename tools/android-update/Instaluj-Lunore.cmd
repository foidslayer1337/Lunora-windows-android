@echo off
setlocal
set "LUNORA_ADB=adb.exe"
where adb.exe >nul 2>nul
if not errorlevel 1 goto device
if exist "%LOCALAPPDATA%\Android\Sdk\platform-tools\adb.exe" (
  set "LUNORA_ADB=%LOCALAPPDATA%\Android\Sdk\platform-tools\adb.exe"
  goto device
)
if defined ANDROID_HOME if exist "%ANDROID_HOME%\platform-tools\adb.exe" (
  set "LUNORA_ADB=%ANDROID_HOME%\platform-tools\adb.exe"
  goto device
)
echo Brak adb.exe. Zainstaluj Android SDK Platform-Tools w Android Studio.
goto failure

:device
"%LUNORA_ADB%" get-state >nul 2>nul
if errorlevel 1 (
  echo Podlacz jeden telefon przez USB, wlacz debugowanie USB i zaakceptuj polaczenie na telefonie.
  goto failure
)
if not exist "%~dp0Lunora-2.0.2-obok.apk" (
  echo Wypakuj caly ZIP do jednego folderu.
  goto failure
)
"%LUNORA_ADB%" install -r "%~dp0Lunora-2.0.2-obok.apk"
if errorlevel 1 goto failure
"%LUNORA_ADB%" shell -T sh < "%~dp0copy-library.sh"
if errorlevel 1 goto failure
"%LUNORA_ADB%" shell am start -n pl.bigp.player.parallel/pl.bigp.player.MainActivity
if errorlevel 1 goto failure
echo Gotowe. Na telefonie wybierz aplikacje Lunora 2.0.2.
pause
exit /b 0

:failure
echo Instalator zakonczyl prace. Stara Lunora i jej playlisty pozostaja na telefonie.
pause
exit /b 1
