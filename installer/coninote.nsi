Unicode True
!include "MUI2.nsh"
!include "LogicLib.nsh"

!define APP_NAME "ConiNote"
!define APP_EXE "coninote.exe"
!define APP_VERSION "0.1.0"
!define APP_PUBLISHER "ConiNote"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\ConiNote"

Name "${APP_NAME}"
OutFile "..\dist\ConiNote-Setup-${APP_VERSION}.exe"
InstallDir "$LOCALAPPDATA\Programs\ConiNote"
InstallDirRegKey HKCU "Software\ConiNote" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "ConiNote Installer"
ShowInstDetails show
ShowUninstDetails show

!define MUI_ABORTWARNING
!define MUI_ICON "coninote.ico"
!define MUI_UNICON "coninote.ico"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Launch ConiNote"
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"

Section "ConiNote (required)" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  SetOverwrite on
  File "..\target\release\${APP_EXE}"
  File "coninote.ico"

  WriteRegStr HKCU "Software\ConiNote" "InstallDir" "$INSTDIR"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  CreateDirectory "$SMPROGRAMS\ConiNote"
  CreateShortcut "$SMPROGRAMS\ConiNote\ConiNote.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\coninote.ico" 0
  CreateShortcut "$SMPROGRAMS\ConiNote\Uninstall ConiNote.lnk" "$INSTDIR\Uninstall.exe"
  CreateShortcut "$DESKTOP\ConiNote.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\coninote.ico" 0

  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "ConiNote"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\coninote.ico"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\coninote.ico"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\ConiNote\ConiNote.lnk"
  Delete "$SMPROGRAMS\ConiNote\Uninstall ConiNote.lnk"
  RMDir "$SMPROGRAMS\ConiNote"
  Delete "$DESKTOP\ConiNote.lnk"

  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "Software\ConiNote"
SectionEnd
