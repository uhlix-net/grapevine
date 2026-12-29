; Grapevine Windows installer. Build from WSL or Windows:
;   makensis /DVERSION=x.y.z /DEXE=<path to grapevine.exe> [/DSIGN=<signing script>] setup.nsi
Unicode true
!ifndef VERSION
  !error "pass /DVERSION="
!endif
!ifndef EXE
  !error "pass /DEXE="
!endif
!ifdef SIGN
  !system '${SIGN} "${EXE}"' = 0
  !uninstfinalize '${SIGN} "%1"' = 0
  !finalize '${SIGN} "%1"' = 0
!endif

!define NAME "Grapevine"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Grapevine"

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"

!define MUI_ICON "..\..\src\icons\grapevine-v2.ico"
Name "${NAME}"
OutFile "Output\grapevine_${VERSION}_setup.exe"
InstallDir "$PROGRAMFILES64\${NAME}"
InstallDirRegKey HKLM "${UNINSTKEY}" "InstallLocation"
RequestExecutionLevel admin

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION Launch
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Through explorer.exe so the app does not inherit the installer's admin rights.
Function Launch
  Exec '"$WINDIR\explorer.exe" "$INSTDIR\grapevine.exe"'
FunctionEnd

!macro CloseApp
  nsExec::Exec 'taskkill.exe /IM grapevine.exe'
  Pop $0
  ${If} $0 == 0
    Sleep 2000
    nsExec::Exec 'taskkill.exe /F /IM grapevine.exe'
    Pop $0
  ${EndIf}
!macroend

Function .onInit
  SetRegView 64
  BringToFront
FunctionEnd

Section "Application"
  SetRegView 64
  !insertmacro CloseApp
  SetOutPath "$INSTDIR"
  File "/oname=grapevine.exe" "${EXE}"
  File "/oname=LICENSE.txt" "..\..\..\LICENSE"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  WriteRegStr HKLM "${UNINSTKEY}" "DisplayName"     "${NAME}"
  WriteRegStr HKLM "${UNINSTKEY}" "DisplayVersion"  "${VERSION}"
  WriteRegStr HKLM "${UNINSTKEY}" "Publisher"       "uhlix.net"
  WriteRegStr HKLM "${UNINSTKEY}" "DisplayIcon"     "$INSTDIR\grapevine.exe"
  WriteRegStr HKLM "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${UNINSTKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKLM "${UNINSTKEY}" "URLInfoAbout"    "https://github.com/uhlix-net/grapevine"
  WriteRegDWORD HKLM "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKLM "${UNINSTKEY}" "NoRepair" 1

  SetShellVarContext all
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\grapevine.exe"
  CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\grapevine.exe"

  ; The app updates itself with "/S /UPDATE": start the new version when done.
  ${If} ${Silent}
    ${GetParameters} $0
    ClearErrors
    ${GetOptions} $0 "/UPDATE" $1
    ${IfNot} ${Errors}
      Call Launch
    ${EndIf}
  ${EndIf}
SectionEnd

; Chats and pairing live in %LOCALAPPDATA%\Grapevine and are kept.
Section "Uninstall"
  SetRegView 64
  !insertmacro CloseApp
  Delete "$INSTDIR\grapevine.exe"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  SetShellVarContext all
  Delete "$SMPROGRAMS\${NAME}.lnk"
  Delete "$DESKTOP\${NAME}.lnk"
  DeleteRegKey HKLM "${UNINSTKEY}"
SectionEnd
