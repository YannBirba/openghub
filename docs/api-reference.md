# Référence API de l'agent G HUB (extraite automatiquement)

Source : bundle `app.min.js` (appels `Ax.send(verb, path, …)` et table de bootstrap `{verb,path,action}`) ;
colonne *Live* : réponse à un GET en lecture seule sur l'agent 2025.3 (code résultat + type Protobuf).
`%(id)s` = identifiant d'appareil (`devNNNNNNNN`). Total : 248 chemins.

## /accounts

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/accounts/account_update` | SUBSCRIBE |  |
| `/accounts/get_account` | GET | SUCCESS `accounts.LogiAccount` |
| `/accounts/refresh_account` | GET |  |
| `/accounts/user_info_refreshed` | SUBSCRIBE |  |

## /api

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/api/v1/integration/config_option` | SET |  |
| `/api/v1/integration/enable` | SET |  |
| `/api/v1/integration/install` | SET |  |
| `/api/v1/integration/launch_type` | SET |  |
| `/api/v1/integrations` | GET, SUBSCRIBE | SUCCESS `integrations.Integrations` |
| `/api/v1/integrations/active/instances` | GET, SUBSCRIBE |  |
| `/api/v1/integrations/states` | GET |  |

## /application

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/application` | REMOVE, SET |  |
| `/application/disable` | SET |  |

## /applications

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/applications` | GET, SUBSCRIBE | SUCCESS `applications.Applications` |
| `/applications/all` | GET | INVALID_ARG |
| `/applications/scan` | SET |  |

## /assignment

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/assignment` | SET |  |

## /audio

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/audio/%(id)s/audio_player_state` | SUBSCRIBE |  |
| `/audio/%(id)s/bass_level` | GET |  |
| `/audio/%(id)s/centurion/mixer_mic` | GET, SET |  |
| `/audio/%(id)s/centurion/mute` | SET |  |
| `/audio/%(id)s/centurion/onboard_equalizer/save` | GET, SET, SUBSCRIBE |  |
| `/audio/%(id)s/centurion/onboard_noise_reduction` | GET, SET, SUBSCRIBE |  |
| `/audio/%(id)s/centurion/volume` | GET, SET, SUBSCRIBE |  |
| `/audio/%(id)s/centurion_mix` | GET, SET, SUBSCRIBE |  |
| `/audio/%(id)s/centurion_mix_info` | GET |  |
| `/audio/%(id)s/equalizer_manager/default_card` | GET |  |
| `/audio/%(id)s/hardware_noise_reduction` | GET, SET |  |
| `/audio/%(id)s/headset_tones` | GET, SET, SUBSCRIBE |  |
| `/audio/%(id)s/lightspeed_connection` | GET, SUBSCRIBE |  |
| `/audio/%(id)s/meter/watch` | SET |  |
| `/audio/%(id)s/mixing_matrix/state` | GET, SUBSCRIBE |  |
| `/audio/%(id)s/molding_prep_mode` | GET |  |
| `/audio/%(id)s/mute` | SET |  |
| `/audio/%(id)s/mute_notification` | SUBSCRIBE |  |
| `/audio/%(id)s/onboard` | GET, SET |  |
| `/audio/%(id)s/pro_equalizer_eeprom` | GET, SET |  |
| `/audio/%(id)s/sidetone` | GET, SET |  |
| `/audio/%(id)s/start_surround_sound_test` | SET |  |
| `/audio/%(id)s/stop_surround_sound_test` | SET |  |
| `/audio/%(id)s/tap_action_list` | GET |  |
| `/audio/%(id)s/tap_user_action` | GET, SET |  |
| `/audio/%(id)s/volume` | GET |  |
| `/audio/%(id)s/volume_notifications` | SUBSCRIBE |  |
| `/audio/sample/card_validation` | GET |  |

## /axis_monitor

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/axis_monitor/%(id)s/packed_monitor` | SET |  |
| `/axis_monitor/event` | SUBSCRIBE |  |

## /battery

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/battery/%(id)s/sleep_timer` | GET, SET, SUBSCRIBE |  |
| `/battery/%(id)s/state` | GET | NO_SUCH_PATH |
| `/battery/state/changed` | SUBSCRIBE |  |

## /card

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/card` | SET |  |

## /cards

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/cards` | GET | INVALID_ARG |
| `/cards/updated` | SUBSCRIBE |  |

## /centurion

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/centurion/%(id)s/start_pairing` | GET, SUBSCRIBE |  |
| `/centurion/%(id)s/stop_pairing` | GET |  |

## /charge_pad

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/charge_pad/%(id)s/charge_control` | GET, SET, SUBSCRIBE |  |
| `/charge_pad/%(id)s/paired_device` | GET, SUBSCRIBE |  |
| `/charge_pad/%(id)s/pairing_disconnect` | SET |  |

## /community

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/community/delete` | REMOVE |  |
| `/community/download` | SET |  |
| `/community/publish` | SET |  |
| `/community/publish/progress` | SUBSCRIBE |  |
| `/community/query` | GET |  |
| `/community/query/defaults` | GET | SUCCESS `community.QueryDefaults` |
| `/community/upvote` | SET |  |
| `/community/user` | GET |  |
| `/community/user/me` | GET, SET, SUBSCRIBE |  |

## /configuration

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/configuration` | GET, SET, SUBSCRIBE | SUCCESS `application.Configuration` |

## /configuration_profile

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/configuration_profile/%(id)s/active_profile` | SET |  |
| `/configuration_profile/%(id)s/active_profile/changed` | SUBSCRIBE |  |
| `/configuration_profile/%(id)s/info` | GET |  |
| `/configuration_profile/%(id)s/profile_names` | SET |  |

## /crash_reporting

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/crash_reporting/manual_event` | GET, SET |  |
| `/crash_reporting/status` | GET, SET | SUCCESS `crash_reporting.Status` |

## /device_mode

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/device_mode/changed` | ?i |  |
| `/device_mode/report` | BROADCAST |  |

## /devices

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/devices/%(id)s/blocker/resolve` | SET |  |
| `/devices/%(id)s/blockers` | GET | SUCCESS `devices.Blockers` |
| `/devices/%(id)s/donotdisturb_state` | GET, SET |  |
| `/devices/%(id)s/driver_info` | GET | SUCCESS `Driver.Info` |
| `/devices/%(id)s/given_name` | SET |  |
| `/devices/%(id)s/onboard_name_length` | GET | NO_SUCH_PATH |
| `/devices/%(id)s/persistent_data` | GET, SET, SUBSCRIBE | SUCCESS `devices.PersistentData` |
| `/devices/%(id)s/security_privacy_dialog/load` | SET |  |
| `/devices/%(id)s/slots/state` | SET |  |
| `/devices/driver_info` | SUBSCRIBE |  |
| `/devices/list` | GET | SUCCESS `Info.List` |
| `/devices/list/known` | GET | SUCCESS `Known.List` |
| `/devices/model/info` | GET | SUCCESS `Model.List` |
| `/devices/pairable` | GET | SUCCESS `Device.List` |
| `/devices/resources` | GET | SUCCESS `Resource.List` |
| `/devices/state/changed` | SUBSCRIBE |  |
| `/devices/subdevices/list` | GET | INVALID_ARG |

## /dfu

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/dfu/dismiss` | SET |  |
| `/dfu/info` | GET, SUBSCRIBE | INVALID_ARG |
| `/dfu/progress` | SUBSCRIBE |  |
| `/dfu/start` | SET |  |
| `/dfu/stop` | SET |  |

## /disable_key

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/disable_key/%(id)s/disabled` | GET |  |

## /driver_registry

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/driver_registry/restart_device` | SUBSCRIBE |  |

## /feature_flags

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/feature_flags` | GET | SUCCESS `application.FeatureFlags` |

## /gshift

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/gshift` | GET, SET, SUBSCRIBE | SUCCESS `devices.GShift` |

## /hosts_info

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/hosts_info/%(id)s/ble` | GET, SUBSCRIBE |  |
| `/hosts_info/%(id)s/bluetooth` | GET, SUBSCRIBE |  |
| `/hosts_info/%(id)s/current` | GET, SUBSCRIBE |  |
| `/hosts_info/%(id)s/remove` | SET |  |

## /illumination_light

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/illumination_light/%(id)s/color_range` | GET |  |

## /input

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/input/%(id)s/fkc/enabled` | GET, SET, SUBSCRIBE |  |
| `/input/%(id)s/fkc/maximum_trigger_count` | GET |  |
| `/input/%(id)s/fn_inversion` | GET, SET |  |
| `/input/%(id)s/fn_inversion/changed` | SUBSCRIBE |  |
| `/input/%(id)s/mstate` | GET, SET | NO_SUCH_PATH |
| `/input/mstate/changed` | SUBSCRIBE |  |

## /input_tracker

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/input_tracker/events` | SUBSCRIBE, UNSUBSCRIBE |  |
| `/input_tracker/options` | SET |  |
| `/input_tracker/start` | SET |  |
| `/input_tracker/stop` | SET |  |

## /integration_manager

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/integration_manager/settings/led_sdk_enabled` | GET, SET, SUBSCRIBE | SUCCESS `integrations.IntegrationManagerSettings` |

## /iprofile

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/iprofile/%(id)s/imported_profile` | SUBSCRIBE, UNSUBSCRIBE |  |

## /keyboard

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/keyboard/%(id)s/game_mode` | GET, SUBSCRIBE |  |

## /lighting

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/lighting/%(id)s/brightness` | GET, SET, SUBSCRIBE | SUCCESS `util.Number` |
| `/lighting/%(id)s/custom/effect/save` | SET, SUBSCRIBE |  |
| `/lighting/%(id)s/custom/effects` | GET | NO_SUCH_PATH |
| `/lighting/%(id)s/firmware/battery/warning` | GET, SET |  |
| `/lighting/%(id)s/firmware/brightness` | GET, SET, SUBSCRIBE |  |
| `/lighting/%(id)s/firmware/effects` | SET |  |
| `/lighting/%(id)s/firmware/pc_shutdown` | GET, SET |  |
| `/lighting/%(id)s/firmware/shutdown` | GET, SET | NO_SUCH_PATH |
| `/lighting/%(id)s/firmware/startup` | GET, SET | SUCCESS `Boot.Effect` |
| `/lighting/%(id)s/keep_alive` | SET |  |
| `/lighting/%(id)s/low_battery` | GET, SET |  |
| `/lighting/%(id)s/low_battery/dismiss` | SET |  |
| `/lighting/%(id)s/master_switch_on` | SUBSCRIBE |  |
| `/lighting/%(id)s/mode` | GET, SUBSCRIBE | SUCCESS `Lighting.Mode` |
| `/lighting/%(id)s/mode/wake` | SET |  |
| `/lighting/%(id)s/power_saving` | GET, SET | SUCCESS `Power.Saving` |
| `/lighting/%(id)s/sleep` | GET, SET | NO_SUCH_PATH |
| `/lighting/%(id)s/state` | GET, SET | SUCCESS `lighting_support.Slots` |
| `/lighting/effect/delete` | REMOVE, SUBSCRIBE |  |
| `/lighting/effect/info` | GET | INVALID_ARG |
| `/lighting/effect/prefabs` | GET | SUCCESS `Effect.Prefabs` |
| `/lighting/effect/presets` | GET | INVALID_ARG |
| `/lighting/effect/save` | SET, SUBSCRIBE |  |
| `/lighting/lamparray/state` | GET, SUBSCRIBE | INVALID_ARG |
| `/lighting/palette/custom` | GET, SET, SUBSCRIBE | SUCCESS `Color.Palette` |
| `/lighting/palette/gsignature` | GET, SUBSCRIBE | SUCCESS `Color.Palette` |
| `/lighting/palette/mono` | GET, SUBSCRIBE |  |
| `/lighting/palette/pastel` | GET, SUBSCRIBE |  |
| `/lighting/palette/vibrant` | GET, SUBSCRIBE |  |
| `/lighting/screen_sampler/refresh_preview` | SET |  |
| `/lighting/turn_off_for_inactivity` | GET, SET, SUBSCRIBE | SUCCESS `util.Enable` |
| `/lighting/viewer` | REMOVE, SET |  |
| `/lighting/viewer/state` | GET | INVALID_ARG |
| `/lighting/viewer/update` | SET |  |

## /mac_activate_camera_permission_dialog

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/mac_activate_camera_permission_dialog` | GET |  |

## /mac_activate_microphone_permission_dialog

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/mac_activate_microphone_permission_dialog` | GET |  |

## /mac_cam_permission_status

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/mac_cam_permission_status` | GET |  |

## /mac_mic_permission_status

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/mac_mic_permission_status` | GET |  |

## /macros

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/macros/validate` | GET |  |

## /microphone

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/microphone/%(id)s/mode` | GET |  |
| `/microphone/%(id)s/polar_pattern` | GET |  |
| `/microphone/%(id)s/test/event/state_changed` | SUBSCRIBE |  |
| `/microphone/%(id)s/test/get_state` | GET |  |
| `/microphone/%(id)s/test/reset` | SET |  |
| `/microphone/mode/changed` | SUBSCRIBE |  |
| `/microphone/polar_pattern/changed` | SUBSCRIBE |  |

## /mouse

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/mouse/%(id)s/angle_snapping` | GET, SET | NO_SUCH_PATH |
| `/mouse/%(id)s/dpi_always_on` | GET, SET | SUCCESS `util.Enable` |
| `/mouse/%(id)s/dpi_correction` | ?a |  |
| `/mouse/%(id)s/dpi_corrections` | GET | NO_SUCH_PATH |
| `/mouse/%(id)s/dpi_shift` | GET, SUBSCRIBE | SUCCESS `Shift.State` |
| `/mouse/%(id)s/dpi_tune/finished` | SUBSCRIBE |  |
| `/mouse/%(id)s/dpi_tune/progress` | SUBSCRIBE |  |
| `/mouse/%(id)s/dpi_tune/start` | SET |  |
| `/mouse/%(id)s/dpi_tune/stop` | SET |  |
| `/mouse/%(id)s/hybrid_engine` | GET, SET |  |
| `/mouse/%(id)s/info` | GET | SUCCESS `mouse.Info` |
| `/mouse/%(id)s/mode_status` | GET, SET, SUBSCRIBE | NO_SUCH_PATH |

## /multibattery

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/multibattery/%(id)s/%(type)s/state` | GET |  |

## /notifications

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/notifications` | SET, SUBSCRIBE |  |
| `/notifications/audio_prompt/languages` | GET, SUBSCRIBE |  |
| `/notifications/config` | GET, SET, SUBSCRIBE | SUCCESS `notifications.Settings` |
| `/notifications/devices/config` | GET, SET | INVALID_ARG |

## /onboard_profiles

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/onboard_profiles/%(id)s/active_profile` | GET, SET, SUBSCRIBE | SUCCESS `onboard_profiles.ProfileSlot` |
| `/onboard_profiles/%(id)s/defragment` | SET |  |
| `/onboard_profiles/%(id)s/disable_profile` | SET |  |
| `/onboard_profiles/%(id)s/edit_profile` | SET |  |
| `/onboard_profiles/%(id)s/enable_profile` | SET |  |
| `/onboard_profiles/%(id)s/onboard_mode` | GET, SET, SUBSCRIBE | SUCCESS `devices.OnboardMode` |
| `/onboard_profiles/%(id)s/profile` | REMOVE, SET |  |
| `/onboard_profiles/%(id)s/profiles` | GET, SUBSCRIBE | SUCCESS `onboard_profiles.ProfileDirectory` |
| `/onboard_profiles/%(id)s/restore_default_profile` | SET |  |
| `/onboard_profiles/%(id)s/restore_defaults` | SET |  |

## /overwolf

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/overwolf/extensions` | GET, SUBSCRIBE |  |
| `/overwolf/extensions/install` | SET |  |

## /profile

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/profile` | REMOVE, SET |  |
| `/profile/active` | GET, SET, SUBSCRIBE | SUCCESS `profiles.ProfileId` |
| `/profile/persistent` | GET, REMOVE, SET, SUBSCRIBE | SUCCESS `profiles.ProfileId` |
| `/profile/prepare_for_publish` | GET |  |
| `/profile/script_id` | SET |  |

## /profiles

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/profiles` | GET | SUCCESS `profiles.Profiles` |
| `/profiles/persistent_features` | GET, REMOVE, SET, SUBSCRIBE | SUCCESS `profiles.PersistentFeatures` |
| `/profiles/update` | SUBSCRIBE |  |

## /receivers

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/receivers/compatible_devices` | GET |  |
| `/receivers/list` | GET | SUCCESS `Info.List` |
| `/receivers/pair` | REMOVE, SET, SUBSCRIBE |  |
| `/receivers/state/changed` | SUBSCRIBE |  |

## /recommendation_timestamp

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/recommendation_timestamp` | GET | SUCCESS `util.Time` |

## /resources

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/resources/localized_packages` | GET | INVALID_ARG |
| `/resources/release_notes` | GET, SET |  |

## /scarif

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/scarif/event` | SET |  |
| `/scarif/status` | GET, SET, SUBSCRIBE |  |

## /script

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/script/delete` | SET |  |
| `/script/description` | SET |  |
| `/script/documentation` | GET |  |
| `/script/duplicate` | SET |  |
| `/script/editor/content` | GET, SET |  |
| `/script/editor/output` | SUBSCRIBE, UNSUBSCRIBE |  |
| `/script/name` | SET |  |
| `/script/new` | GET |  |

## /scripts

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/scripts` | GET, SUBSCRIBE | SUCCESS `scripting.Scripts` |

## /settings

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/settings/error` | SUBSCRIBE |  |

## /surface_tuning

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/surface_tuning/%(id)s/abort` | SET |  |
| `/surface_tuning/%(id)s/active` | SET |  |
| `/surface_tuning/%(id)s/event` | SUBSCRIBE |  |
| `/surface_tuning/%(id)s/save` | SET |  |
| `/surface_tuning/%(id)s/start` | SET |  |
| `/surface_tuning/%(id)s/surface` | REMOVE |  |
| `/surface_tuning/%(id)s/surfaces` | GET |  |

## /unified_profiles

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/unified_profiles/activities` | GET, SUBSCRIBE | NO_SUCH_PATH |
| `/unified_profiles/activities/active` | GET, SUBSCRIBE |  |
| `/unified_profiles/activity/persistent` | GET |  |
| `/unified_profiles/statuses` | GET | NO_SUCH_PATH |

## /updates

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/updates/channel` | GET, SET, SUBSCRIBE | SUCCESS `updates.Channel` |
| `/updates/check_now` | SET |  |
| `/updates/download` | SET |  |
| `/updates/install` | SET |  |
| `/updates/periodic_check` | GET, SET, SUBSCRIBE |  |
| `/updates/pipeline` | GET |  |
| `/updates/pipeline/info` | GET | SUCCESS `updates.Depository` |
| `/updates/repair_configuration` | GET |  |
| `/updates/reset` | SET |  |
| `/updates/restart_now` | SET |  |
| `/updates/status` | GET, SUBSCRIBE | SUCCESS `updates.Status` |

## /uvc

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/uvc/%(id)s/deep/settings` | GET, SUBSCRIBE | SUCCESS `Webcam.DeepSettings` |
| `/uvc/%(id)s/global/settings` | GET, SUBSCRIBE | SUCCESS `Webcam.BroadcastMode` |
| `/uvc/showmode/notification` | SUBSCRIBE |  |

## /wireless

| Chemin | Verbes | Live (GET) |
|---|---|---|
| `/wireless/%(id)s/report_rate` | GET, SET, SUBSCRIBE | NO_SUCH_PATH |
