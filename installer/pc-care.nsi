; PC Care NSIS installer
; Built by scripts/build-nsis-installer.ps1 after package-portable stages the payload.
; Local installer only. This script does not upload anywhere.

!include "MUI2.nsh"
!include "x64.nsh"

!ifndef PRODUCT_VERSION
  !define PRODUCT_VERSION "0.0.0"
!endif
!ifndef STAGE_DIR
  !error "STAGE_DIR must be passed via /DSTAGE_DIR=..."
!endif
!ifndef OUT_FILE
  !define OUT_FILE "PC Care Setup.exe"
!endif

!define PRODUCT_NAME "PC Care"
!define APP_EXE "PC Care.exe"

Name "${PRODUCT_NAME}"
OutFile "${OUT_FILE}"
InstallDir "$PROGRAMFILES64\PC Care"
InstallDirRegKey HKLM "Software\PC Care" "InstallDir"
RequestExecutionLevel admin
Unicode true
SetCompressor /SOLID lzma

!define MUI_ABORTWARNING
!define MUI_ICON "${STAGE_DIR}\icon.ico"
!define MUI_UNICON "${STAGE_DIR}\icon.ico"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

!macro StopPcCare UID
  DetailPrint "Stopping PC Care if it is still running..."
  ExecWait 'taskkill /IM "PC Care.exe" /F /T' $0
  ExecWait 'taskkill /IM pc-care.exe /F /T' $0
  Sleep 500
!macroend

Section "${PRODUCT_NAME}" SecMain
  !insertmacro StopPcCare install
  SetOutPath "$INSTDIR"
  File /r "${STAGE_DIR}\*.*"

  WriteRegStr HKLM "Software\PC Care" "InstallDir" "$INSTDIR"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PCCare" "DisplayName" "${PRODUCT_NAME}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PCCare" "DisplayVersion" "${PRODUCT_VERSION}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PCCare" "Publisher" "PC Care"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PCCare" "UninstallString" "$\"$INSTDIR\Uninstall.exe$\""
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PCCare" "NoModify" 1
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PCCare" "NoRepair" 1

  CreateDirectory "$SMPROGRAMS\PC Care"
  CreateShortCut "$SMPROGRAMS\PC Care\PC Care.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
  CreateShortCut "$SMPROGRAMS\PC Care\Uninstall PC Care.lnk" "$INSTDIR\Uninstall.exe"
  CreateShortCut "$DESKTOP\PC Care.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0

  WriteUninstaller "$INSTDIR\Uninstall.exe"
SectionEnd

Section "Uninstall"
  !insertmacro StopPcCare uninstall
  Delete "$DESKTOP\PC Care.lnk"
  Delete "$SMPROGRAMS\PC Care\PC Care.lnk"
  Delete "$SMPROGRAMS\PC Care\Uninstall PC Care.lnk"
  RMDir "$SMPROGRAMS\PC Care"
  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\icon.ico"
  Delete "$INSTDIR\README-PORTABLE.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PCCare"
  DeleteRegKey HKLM "Software\PC Care"
SectionEnd
