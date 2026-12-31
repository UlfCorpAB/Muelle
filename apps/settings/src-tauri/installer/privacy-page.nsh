!ifndef MUELLE_PRIVACY_PAGE_INCLUDED
!define MUELLE_PRIVACY_PAGE_INCLUDED
!include nsDialogs.nsh

Var MuellePrivacyCheckbox

LangString MuellePrivacyTitle 1033 "Privacy"
LangString MuellePrivacySubtitle 1033 "Optional connections and your preferences"
LangString MuellePrivacyBody 1033 "Muelle has no analytics or telemetry. Updates contact GitHub. AI usage reads client credentials locally and authenticates only with its provider.$\r$\n$\r$\nWeather is enabled by default and needs a city or Windows location permission. Approximate coordinates go to Open-Meteo; city lookup may use BigDataCloud. Selected wallpapers download from GitHub. These services see your IP.$\r$\n$\r$\nPreferences and caches stay on your PC. Optional connections can be disabled in Settings. Updates preserve existing choices."
LangString MuellePrivacyLink 1033 "Full privacy policy and service policies"
LangString MuellePrivacyOfflineLabel 1033 "Disable update checks, AI usage and weather on first launch"
LangString MuellePrivacyExisting 1033 "An existing configuration was found. Change these choices in Settings."

Function MuellePrivacyPage
  IfSilent 0 +2
    Abort
  ${If} $PassiveMode = 1
  ${OrIf} $UpdateMode = 1
    Abort
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "$(MuellePrivacyTitle)" "$(MuellePrivacySubtitle)"
  nsDialogs::Create 1018
  Pop $R0
  ${If} $R0 == error
    Abort
  ${EndIf}
  ${NSD_CreateLabel} 0 0 100% 58% "$(MuellePrivacyBody)"
  Pop $R0
  ${NSD_CreateLink} 0 62% 100% 8% "$(MuellePrivacyLink)"
  Pop $R0
  ${NSD_OnClick} $R0 MuelleOpenPrivacyPolicy
  ${NSD_CreateCheckbox} 0 74% 100% 12% "$(MuellePrivacyOfflineLabel)"
  Pop $MuellePrivacyCheckbox
  ${If} ${FileExists} "$APPDATA\Muelle\config.json"
    EnableWindow $MuellePrivacyCheckbox 0
    ${NSD_CreateLabel} 0 87% 100% 12% "$(MuellePrivacyExisting)"
    Pop $R0
  ${ElseIf} $MuellePrivacyOffline = 1
    ${NSD_SetState} $MuellePrivacyCheckbox ${BST_CHECKED}
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function MuellePrivacyLeave
  ${NSD_GetState} $MuellePrivacyCheckbox $MuellePrivacyOffline
FunctionEnd

Function MuelleOpenPrivacyPolicy
  Pop $R0
  ExecShell "open" "https://muelle.crafter.run/privacy"
FunctionEnd
!endif
