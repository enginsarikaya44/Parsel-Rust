@echo off
chcp 65001 >nul
setlocal
cd /d "%~dp0"
rem ================================================================
rem  Yeni sürüm yayınlama
rem   1. Cargo.toml içindeki version satırını artırın (ör. 1.2.0 -> 1.3.0)
rem   2. CHANGELOG.md dosyasına "## 1.3.0" başlıklı bölümü yazın
rem   3. Bu dosyayı çalıştırın
rem  Sonuç: Output\ klasöründe kurulum dosyası, exe'ler ve SHA256SUMS.txt;
rem  GitHub CLI (gh) kuruluysa GitHub'da v<sürüm> sürümü dosyalarıyla oluşturulur.
rem  Kurulu Parsel'ler bu sürümü bir gün içinde kendiliğinden bulur.
rem ================================================================
set VER=
for /f "tokens=3" %%v in ('findstr /b /c:"version = " Cargo.toml') do if not defined VER set VER=%%~v
if not defined VER (echo Cargo.toml icinde surum bulunamadi & pause & exit /b 1)
echo === Parsel %VER% yayinlaniyor ===

cargo build --release || goto :err
if not exist dist mkdir dist
if not exist Output mkdir Output
copy /y target\release\parsel.exe dist\ >nul
copy /y target\release\parsel-cli.exe dist\ >nul
copy /y dist\parsel.exe Output\ >nul
copy /y dist\parsel-cli.exe Output\ >nul

set ISCC=
where iscc >nul 2>nul && set ISCC=iscc
if not defined ISCC if exist "%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe" set ISCC="%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe"
if not defined ISCC (echo Inno Setup 6 gerekli: https://jrsoftware.org/isdl.php & pause & exit /b 1)
%ISCC% /Q /DAppVersion=%VER% installer.iss || goto :err

rem SHA-256 özetleri (Parsel indirdiği dosyaları bununla doğrular)
powershell -NoProfile -Command "$f='Parsel-Setup-%VER%.exe','parsel.exe','parsel-cli.exe'; $f | %% { (Get-FileHash -Algorithm SHA256 (Join-Path 'Output' $_)).Hash.ToLower() + '  ' + $_ } | Set-Content -Encoding ascii Output\SHA256SUMS.txt" || goto :err
type Output\SHA256SUMS.txt

rem sürüm notları: CHANGELOG.md içindeki "## %VER%" bölümü
powershell -NoProfile -Command "$t=Get-Content -Raw -Encoding UTF8 CHANGELOG.md; if ($t -match '(?ms)^## %VER%\s*\r?\n(.*?)(?=^## |\z)') { $matches[1].Trim() } else { 'Parsel %VER%' }" > Output\notes.md

where gh >nul 2>nul || (
  echo.
  echo GitHub CLI bulunamadi. Surumu elle olusturun: etiket v%VER%, dosyalar Output\ klasorunde.
  pause & exit /b 0
)
gh release create v%VER% "Output\Parsel-Setup-%VER%.exe" "Output\parsel.exe" "Output\parsel-cli.exe" "Output\SHA256SUMS.txt" --title "Parsel %VER%" --notes-file Output\notes.md || goto :err
echo.
echo Yayinlandi: v%VER%
pause
exit /b 0
:err
echo HATA: yayinlama basarisiz.
pause
exit /b 1
