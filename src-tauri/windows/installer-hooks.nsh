!include nsDialogs.nsh

Var LookItCliCheckbox
Var LookItCliSelected
!define LOOKIT_WELCOME "此向导会将 LookIt 灵动岛安装到当前用户。"
!define MUI_WELCOMEPAGE_TEXT "${LOOKIT_WELCOME}"
!define MUI_PAGE_CUSTOMFUNCTION_SHOW LookItShowCliOption

Function LookItShowCliOption
  ${GetOptions} $CMDLINE "/UPDATE" $0
  ${IfNot} ${Errors}
    Return
  ${EndIf}
  ClearErrors
  IfFileExists "$LOCALAPPDATA\agy\bin\agy.exe" existing
  SearchPath $0 "agy.exe"
  StrCmp $0 "" +2
  Goto existing
  IfFileExists "$LOCALAPPDATA\Programs\Antigravity\Antigravity.exe" desktop
  IfFileExists "$LOCALAPPDATA\Programs\Antigravity IDE\Antigravity IDE.exe" desktop
  IfFileExists "$PROGRAMFILES64\Antigravity\Antigravity.exe" desktop
  IfFileExists "$PROGRAMFILES64\Antigravity IDE\Antigravity IDE.exe" desktop
  IfFileExists "$APPDATA\Antigravity\User\." desktop
  IfFileExists "$APPDATA\Antigravity IDE\User\." desktop
  Return
  existing:
    StrCpy $2 "已检测到 Antigravity CLI。勾选下方选项，LookIt 会接入已有 CLI 的额度状态栏。"
    Goto showOption
  desktop:
    StrCpy $2 "已检测到 Antigravity 桌面端。勾选下方选项，LookIt 会从 Google 下载并安装官方 CLI，自动配置额度状态栏。"
  showOption:
    ${NSD_CreateCheckbox} 120u 176u 195u 16u "接入 Antigravity 额度同步（可选）"
    Pop $LookItCliCheckbox
    SetCtlColors $LookItCliCheckbox 000000 FFFFFF
    System::Call 'user32::GetParent(p $LookItCliCheckbox)p.r0'
    FindWindow $1 "Static" "${LOOKIT_WELCOME}" $0
    SendMessage $1 ${WM_SETTEXT} 0 "STR:${LOOKIT_WELCOME}$\r$\n$\r$\n$2$\r$\n$\r$\n接入后会打开官方 CLI。首次使用请按 Google 提示登录。也可以稍后在灵动岛的额度页开启。"
    ${If} $LookItCliSelected == ${BST_CHECKED}
      ${NSD_Check} $LookItCliCheckbox
    ${Else}
      ${NSD_Uncheck} $LookItCliCheckbox
    ${EndIf}
    ${NSD_OnClick} $LookItCliCheckbox LookItCliOptionChanged
FunctionEnd

Function LookItCliOptionChanged
  Pop $0
  ${NSD_GetState} $0 $LookItCliSelected
FunctionEnd

!macro NSIS_HOOK_POSTINSTALL
  ${If} $LookItCliSelected == ${BST_CHECKED}
  ${AndIfNot} ${Silent}
  ${AndIf} $PassiveMode != 1
  ${AndIf} $UpdateMode != 1
    DetailPrint "正在接入 Antigravity 官方 CLI…"
    ClearErrors
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --setup-antigravity-cli' $0
    IfErrors 0 +2
    StrCpy $0 1
    ${If} $0 == 0
      ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --open-antigravity-cli' $0
      IfErrors 0 +2
      StrCpy $0 1
      ${If} $0 != 0
        MessageBox MB_OK "状态栏已接入。可在灵动岛的额度页重新打开官方 CLI。"
      ${EndIf}
    ${ElseIf} $0 == 2
      MessageBox MB_OK "已保留你现有的自定义或停用的状态栏设置。可在灵动岛的额度页查看。"
    ${Else}
      MessageBox MB_OK "LookIt 已安装。Antigravity 接入未完成，可在灵动岛的额度页重试。"
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode != 1
    IfFileExists "$INSTDIR\${MAINBINARYNAME}.exe" 0 +2
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --disconnect-antigravity-cli'
  ${EndIf}
!macroend
