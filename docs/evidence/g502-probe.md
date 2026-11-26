# Probe HID++ en lecture seule — G502 HERO réelle (2026-11-13)

Commande : `probe.exe` (crates/ogh-hid/examples/probe.rs, build x86_64-pc-windows-gnu), lancé sous Windows avec l'agent G HUB actif. Aucune écriture. N° d'unité et chemin d'instance anonymisés.

```
=== 046d:c08b \\?\HID#VID_046D&PID_C08B&MI_01&Col05#8&XXXXXXXX&0&0004#{4d1e55b2-f16f-11cf-88cb-001111000030} ===
  name      : G502 HERO Gaming Mouse
  kind      : Some(Mouse)
  protocol  : HID++ 4.2 (device index 0xFF)
  unit/model: 00000000 / C08B00000000
  firmware  : MainApplication U1 27.03.B0010 (active true, pid c08b)
  firmware  : Bootloader BOT 81.00.B0002 (active false, pid aae6)
  features  :
    [ 0] 0x0000 v1  Root                   
    [ 1] 0x0001 v1  FeatureSet             
    [ 2] 0x8070 v3  ColorLedEffects        
    [ 3] 0x0003 v2  DeviceFwVersion        
    [ 4] 0x0005 v0  DeviceName             
    [ 5] 0x1300 v0  LedSwControl           
    [ 6] 0x18A1 v0  Internal               hidden,eng
    [ 7] 0x1E00 v0  EnableHiddenFeatures   hidden
    [ 8] 0x1E22 v0  Unknown                hidden,eng
    [ 9] 0x1EB0 v0  TdeAccessToNvm         hidden,eng
    [10] 0x2201 v1  AdjustableDpi          
    [11] 0x8060 v0  AdjustableReportRate   
    [12] 0x8100 v0  OnboardProfiles        
    [13] 0x8110 v0  MouseButtonSpy         
    [14] 0x00C2 v0  DfuControlSigned       
    [15] 0x1801 v0  Unknown                hidden,eng
    [16] 0x1802 v0  Internal               hidden,eng
    [17] 0x1806 v5  Internal               hidden,eng
    [18] 0x18B1 v0  Internal               hidden,eng
  dpi       : 800 (default 1000), range Some(100)..Some(25600) step Some(50)
  rate      : 1000 Hz, supported [1000, 500, 250, 125]
  led zone 0: Primary, effects [00, 01, 0A, 03], current ?
  led zone 1: Logo, effects [00, 01, 0A, 03], current ?
  onboard   : mode Host, active 0x0000, memory model 1, profile format 2, macro format 1
              5 profiles (+5 ROM), 11 buttons, 16 sectors x 256 bytes, layout 0x0A, info 0x01, directory valid
    slot 1 sector 0x0001 on  name "PROFILE_NAME_DEFAULT" rate 1000 Hz dpi [800, 0, 0, 0, 0] (default #0, shift #0) leds [fixed #00FFFF, fixed #00FFFF]
      buttons: mouse 0x0001 | mouse 0x0002 | mouse 0x0004 | NoAction(0) | mouse 0x0008 | macro 0x6:0x0 | key 01+3E | NoAction(0) | NoAction(0) | TiltRight(0) | TiltLeft(0)
    slot 2 sector 0x0002 on  name "PROFILE_NAME_DEFAULT" rate 1000 Hz dpi [800, 0, 0, 0, 0] (default #0, shift #0) leds [fixed #00FFFF, fixed #00FFFF]
      buttons: mouse 0x0001 | mouse 0x0002 | mouse 0x0004 | mouse 0x0008 | mouse 0x0010 | key 00+20 | NoAction(0) | NoAction(0) | key 00+0F | TiltRight(0) | TiltLeft(0)
    slot 3 sector 0x0003 on  name "PROFILE_NAME_DEFAULT" rate 1000 Hz dpi [800, 0, 0, 0, 0] (default #0, shift #0) leds [cycle 8000ms 0%, cycle 8000ms 0%]
      buttons: mouse 0x0001 | mouse 0x0002 | mouse 0x0004 | NoAction(0) | NoAction(0) | macro 0x6:0x42 | NoAction(0) | NoAction(0) | NoAction(0) | NoAction(0) | NoAction(0)
    slot 4 sector 0x0004 on  name "" rate 1000 Hz dpi [800, 0, 0, 0, 0] (default #0, shift #0) leds [fixed #FFDC00, fixed #FFDC00]
      buttons: mouse 0x0001 | mouse 0x0002 | mouse 0x0004 | mouse 0x0008 | mouse 0x0010 | ShiftDpi(255) | PreviousDpi(255) | NextDpi(255) | CycleProfile(255) | TiltRight(255) | TiltLeft(255)
    slot 5 sector 0x0005 on  name "" rate 1000 Hz dpi [800, 0, 0, 0, 0] (default #0, shift #0) leds [fixed #8000FF, fixed #8000FF]
      buttons: mouse 0x0001 | mouse 0x0002 | mouse 0x0004 | mouse 0x0008 | mouse 0x0010 | ShiftDpi(255) | PreviousDpi(255) | NextDpi(255) | CycleProfile(255) | TiltRight(255) | TiltLeft(255)

```

## Comparaison avec les hypothèses du simulateur
- 0x8070 ColorLedEffects v3 confirmé (pas 0x8071).
- Identifiants d'effets réels : 0x00, 0x01, 0x0A, 0x03 (le simulateur supposait 0..3).
- Mémoire : 16 secteurs x 256 octets (le simulateur supposait 255), format de profil 2, 5 profils + 5 ROM, 11 boutons.
- Table des features réelle : 19 entrées (dont 0x1300, 0x8110, 0x00C2 et features cachées).
- Concordance exacte avec l'API G HUB live : mode Host (onboardMode false), slot 1 = 1000 Hz, DPI [800,0,0,0,0], LED fixe #00FFFF, touche modificateur 1 + 0x3E.

## 0x1300 LedSwControl (lecture seule, 2026-11-26)

```
  led sw    : count [02], swControl [00]
    led 0: info [00, 02, 03, 00, 03, 07] state [00, 01] nv [00, 04]
    led 1: info [01, 03, 03, 00, 03, 00] state [01, 01] nv [01, 00]
```

Fonctions (getLedCount 0, getLedInfo 1, getSwControl 2, getLedState 4,
getNvConfig 6) confirmées dans lghub_agent.exe. LED 0 = LED DPI : modes NV
acceptés 0x07 (AlwaysOff 1, AlwaysOn 2, OnThenOff 4), valeur 0x04 avec
« DPI toujours allumé » désactivé dans G HUB.
