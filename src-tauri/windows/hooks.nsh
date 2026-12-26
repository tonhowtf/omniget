!include LogicLib.nsh
!include x64.nsh

!macro NSIS_HOOK_PREINSTALL
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "OmniGet needs 64-bit Windows (x64). This computer runs 32-bit Windows, so nothing was installed." /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
!macroend
