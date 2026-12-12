; Native setup wizard for the Linux browser under WSLg.
Unicode true
!include "MUI2.nsh"
!include "x64.nsh"
Name "Bomby ${VERSION} for WSLg"
OutFile "../target/Bomby-${VERSION}-Windows-WSLg-x64.exe"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ShowInstDetails show
!define MUI_ICON "../target/bomby.ico"
BrandingText "Bomby  /  Windows with WSLg"
!define MUI_WELCOMEPAGE_TITLE "Install Bomby for WSLg"
!define MUI_WELCOMEPAGE_TEXT "Bomby runs as a Linux desktop app on Windows 11 through WSLg. You need WSL 2 and a configured Ubuntu-24.04 distribution on an x64 PC.$\r$\n$\r$\nSetup will use the root account in that distribution to install Bomby and its dependencies with APT. Internet access is required. Your default Windows browser will stay unchanged.$\r$\n$\r$\nClick Install to continue."
!define MUI_FINISHPAGE_TITLE "Bomby is ready"
!define MUI_FINISHPAGE_TEXT "Open Bomby from the Windows Start menu under Ubuntu-24.04, or run bomby in your Ubuntu terminal.$\r$\n$\r$\nTo uninstall, run sudo apt remove bomby in Ubuntu-24.04."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_LANGUAGE "English"

Section "Install"
  SetErrorLevel 1
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "This build requires an x64 Windows PC."
    Abort
  ${EndIf}
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File "/oname=bomby.deb" "../target/bomby_${VERSION}_amd64.deb"
  File "/oname=install.sh" "wsl-install.sh"
  DetailPrint "Checking Ubuntu-24.04 and WSLg..."
  nsExec::ExecToLog '"$WINDIR\Sysnative\wsl.exe" --distribution Ubuntu-24.04 --cd "$PLUGINSDIR" --exec /bin/bash ./install.sh check'
  Pop $0
  ${If} $0 != 0
    MessageBox MB_ICONSTOP "Ubuntu-24.04 with WSLg is required. In an administrator terminal, run wsl --install -d Ubuntu-24.04 then finish creating your Linux user. Restart if prompted and run this installer again."
    Abort
  ${EndIf}
  DetailPrint "Installing the bundled package in Ubuntu-24.04..."
  nsExec::ExecToLog '"$WINDIR\Sysnative\wsl.exe" --distribution Ubuntu-24.04 --user root --cd "$PLUGINSDIR" --exec /bin/bash ./install.sh install ${DEB_SHA}'
  Pop $0
  ${If} $0 != 0
    MessageBox MB_ICONSTOP "Installation failed. Check the log above and your Ubuntu package manager, then try again."
    Abort
  ${EndIf}
  SetErrorLevel 0
SectionEnd
