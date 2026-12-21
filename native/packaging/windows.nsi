Unicode true
RequestExecutionLevel user
!include "MUI2.nsh"
!define VERSION "0.1.0-alpha.16"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\ZParty"
!define MUI_ICON "icons\icon.ico"
!define MUI_UNICON "icons\icon.ico"
Name "ZParty"
OutFile "..\..\release\ZParty-Windows-x64.exe"
InstallDir "$LOCALAPPDATA\ZParty"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
VIProductVersion "0.1.0.16"
VIAddVersionKey "ProductName" "ZParty"
VIAddVersionKey "FileDescription" "ZParty Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "ZParty"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Russian"

Section
  SetOutPath "$INSTDIR"
  File /oname=zparty.exe "..\target\x86_64-pc-windows-msvc\release\zparty-native.exe"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\ZParty.lnk" "$INSTDIR\zparty.exe"
  WriteRegStr HKCU "${KEY}" "DisplayName" "ZParty"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\zparty.exe"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  Delete "$SMPROGRAMS\ZParty.lnk"
  Delete "$INSTDIR\zparty.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${KEY}"
SectionEnd
