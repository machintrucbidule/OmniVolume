# Specification

What OmniVolume must do, and how each point is checked.

A requirement is checked by an automated test of the `omnivolume-core`
library (named below, run with `cargo test -p omnivolume-core`), or by hand
on the real headset. Hand checks were done on an Arctis Nova Pro Omni on
2026-11-28; they are not repeated automatically, so a change to the code they
cover calls for doing them again. "Not verified" means exactly that.

## Synchronisation

**R1. A wheel movement moves the Windows slider.**
Tests: `sync::wheel_movement_puts_the_slider_on_an_even_percentage`,
`controller::each_side_is_driven_through_its_port`. By hand: both wheels.

**R2. A change of the Windows slider, by key or by mouse, sets the hardware
volume.**
Tests: `sync::every_key_press_is_written_to_the_device`,
`mapping::every_keyboard_step_changes_the_device`. By hand: keys, held key,
mouse drag.

**R3. Neither side can make the other oscillate.** Three independent guards:
the program's own slider changes are flagged and ignored; Windows changes are
ignored for 250 ms after a wheel movement; a Windows change that matches the
hardware value already set does nothing.
Tests: `sync::own_windows_change_is_ignored`,
`sync::stale_windows_notification_cannot_fight_the_wheel`,
`sync::windows_changes_count_again_once_the_hold_is_over`,
`sync::windows_change_that_stays_on_the_same_position_sends_nothing`, and
the property `sync::an_unflagged_echo_of_any_command_ends_the_exchange`,
which covers every grid and every curve. By hand: fast wheel, held keys.

**R4. No value outside the hardware range (`0x00` to `0x38`) is ever sent.**
Tests: property `sync::no_sequence_of_events_writes_outside_the_device_range`,
`mapping::results_are_always_in_range`,
`mapping::garbage_scalars_are_brought_back_into_range`,
`protocol::set_volume_accepts_both_ends_and_refuses_beyond_the_quietest`,
`protocol::set_volume_matches_the_layout_confirmed_on_the_device`.

**R5. The wheel is read as an absolute value, never by counting reports.**
Tests: `protocol::captured_reports_decode_to_the_observed_events`,
`protocol::truncated_reports_are_errors_not_a_default_volume`,
`protocol::report_from_another_collection_is_rejected`.

**R6. When the headset connects, the Windows slider is applied to it.**
Test: `sync::connecting_applies_the_windows_volume_to_the_device`.

## Slider grid

**R7. On even percentages, the program only ever places the slider on a
multiple of 2 %.**
Tests: property `sync::the_slider_is_only_ever_placed_on_an_even_percentage`,
`mapping::wheel_values_land_on_even_percentages`,
`mapping::slider_position_survives_a_trip_through_the_device`.

**R8. On headset levels, every wheel notch moves the slider, and a key press
from rest moves the hardware by exactly one value.**
Tests: `sync::on_the_headset_grid_every_wheel_notch_moves_the_slider`,
property `sync::on_the_headset_grid_a_key_press_from_rest_moves_exactly_one_value`.
By hand: both. This holds with the linear curve.

**R9. On headset levels, the slider is put back on the exact position only
once it is quiet, never during a movement, and at once after the key press
that shows the indicator.**
Tests: `sync::on_the_headset_grid_the_slider_is_snapped_once_it_is_quiet`,
`sync::on_the_headset_grid_a_drag_is_followed_and_not_corrected_on_the_way`,
`sync::on_the_headset_grid_the_key_echo_after_a_wheel_move_is_corrected_at_once`,
`sync::on_the_headset_grid_a_key_echo_that_lands_right_is_left_alone`.
By hand: mouse drag, wheel.

**R10. The grid can be changed while running.**
Tests: `sync::switching_to_the_headset_grid_brings_the_slider_to_the_exact_position`,
`sync::switching_back_to_the_windows_grid_cancels_the_pending_correction`.
By hand: from the menu.

## Volume curve

**R11. Every curve keeps both ends of the slider on both ends of the
hardware range, is never quieter than the linear one, and never maps louder
to quieter.**
Tests: `mapping::every_curve_keeps_both_ends_where_they_are`,
`mapping::stronger_curves_keep_the_device_louder_low_on_the_slider`,
properties `mapping::a_curve_never_makes_the_device_quieter_than_the_linear_one`,
`mapping::on_every_curve_louder_never_maps_to_quieter`,
`mapping::on_every_curve_a_hardware_value_survives_a_trip_through_the_slider`.
By hand: by ear.

**R12. Changing the curve leaves the slider where it is and gives the
hardware its new value.**
Tests: `sync::changing_the_curve_gives_the_device_its_new_value_and_leaves_the_slider`,
`sync::changing_the_curve_while_paused_or_unplugged_touches_nothing`.

## Outputs

**R13. The program only acts while the default Windows output is one of the
headset's; otherwise nothing is touched.**
Test: `sync::nothing_is_touched_while_no_output_is_followed`. By hand:
switching to another output and back. Recognising an output by its name is
not covered by a test.

**R14. When an output starts being followed, nothing gets louder: the
quieter side wins.**
Tests: `sync::a_louder_new_output_is_brought_down_to_the_device`,
`sync::a_quieter_new_output_brings_the_device_down`,
`sync::the_wheel_is_remembered_while_paused`,
`sync::an_output_followed_before_the_device_is_there_wins_at_connection`,
property `sync::following_a_new_output_never_makes_anything_louder`.
By hand: both directions, and across a restart of SteelSeries GG.

## Devices

**R15. Only known headsets are used; any other device of the vendor is left
alone. A volume command is only ever built for a value within the range, in
the form belonging to the model's family, and never for a report too short
to hold it. Models never checked on real hardware can be turned off.**
Tests: `devices::other_devices_of_the_vendor_are_left_alone`,
`devices::each_family_is_given_its_own_command`,
`devices::unchecked_models_can_be_turned_off`,
`devices::only_one_model_is_marked_as_checked`,
`devices::the_checked_headset_is_always_used`,
`devices::a_product_id_names_one_model_only`,
`protocol::the_omni_command_is_the_one_confirmed_on_the_device_for_every_value`,
`protocol::the_nova_pro_wireless_command_has_the_published_layout`,
`protocol::no_command_is_built_out_of_range_or_for_a_report_too_short`.
Not verified: anything about the models other than the Omni, for lack of
hardware. What is sent to them comes from public sources or from the
assumption that they behave like the Omni; nobody has confirmed it.

**R25. The headset's battery level is known as soon as the headset
connects, then follows what the device announces. Only the model checked on
real hardware is asked for it; a model of the same family is only listened
to; no level is shown for a headset that cannot be reached or for a value
that is not a percentage. A headset switched off is said so in the tooltip
and the menu.**
Tests: `protocol::the_status_query_is_the_one_the_device_answered`,
`protocol::the_status_reply_gives_the_level_its_owner_read_on_the_device`,
`protocol::other_reports_of_the_command_collection_are_not_battery_levels`,
`protocol::no_level_is_shown_for_a_headset_that_is_away_or_a_value_out_of_range`,
`protocol::captured_reports_decode_to_the_observed_events`,
`protocol::switching_the_headset_off_and_on_is_announced`,
`devices::only_the_checked_headset_is_asked_for_its_battery`.
By hand, on 2026-11-29: the level shown at start against the one the
headset gives. On 2026-11-30: the headset switched off and on while the
program runs, and the program started with the headset off.

**R16. A lost headset is looked for again for about ten seconds, with a
growing delay, then waited for: the search resumes when Windows reports
that a HID interface appeared. A failed write counts as a loss.**
Tests: `reconnect::first_attempt_is_due_immediately`,
`reconnect::delay_doubles_up_to_the_ceiling`,
`reconnect::remaining_wait_shrinks_as_time_passes_and_never_goes_negative`,
`reconnect::success_resets_the_delay_for_the_next_loss`,
`controller::failed_write_drops_the_device_until_it_reconnects`,
`sync::nothing_is_written_while_the_device_is_gone_then_windows_wins`.
By hand: unplugging and plugging back, before the wait on device arrival
was added; that wait itself has no automated test.

## Settings, log, shell integration

**R17. Settings are read from a commented text file; a file with a mistake
is refused as a whole, with the line, and the defaults are used. A valid
file that lacks a setting, because an older version wrote it, is written
again with its values and the missing settings at their defaults.**
Tests: `config::what_is_written_is_read_back_the_same`,
`config::a_file_lacking_a_setting_is_incomplete`,
`config::an_empty_file_means_the_defaults`,
`config::what_a_text_editor_adds_is_tolerated`,
`config::mistakes_are_refused_with_their_line`. By hand: a deliberate
mistake, then repair from the menu; on 2026-11-30, a file without
`low_battery_alert` completed at start.

**R18. The log cannot grow past twice its limit, and no line is lost to the
limit.**
Tests: `logfile::lines_are_appended_in_order_and_the_folder_is_created`,
`logfile::a_full_file_becomes_the_older_generation`,
`logfile::only_one_older_generation_is_kept_and_the_size_stays_bounded`,
`logfile::a_line_longer_than_the_limit_is_still_written`. By hand: content
and local time of the lines.

**R19. The program has no window; its state and its settings are in the
menu of a notification-area icon.**
By hand only: the icon, the tooltip, every menu line, Quit.

**R26. On request, the icon shows the headset's battery level instead of
the program icon, whenever that level is known.** Four styles, chosen from
a submenu: a number as large as the icon allows; the same at three quarters
of that; a gauge; a gauge with the number inside. A number alone is light
on a dark taskbar and dark on a light one, and orange from 20 % down. The
gauge empties; it is green down to 80 %, then turns yellow and red by
degrees. With the number inside, the whole battery takes that colour, deeper,
and the digits are white. The level is also a line of the tooltip and of the menu, whatever the icon
shows. While the headset charges from a cable, every style gets a lightning
bolt in its top right corner and the tooltip and menu line add "charging";
the program icon is never changed. Nothing changes size for the bolt and it
never covers a digit: the numbers always leave it room and slide away from
it while charging; the gauge stays in place, the bolt over its corner.
Tests: `config::each_tray_icon_has_its_own_word_and_the_first_one_kept_its_meaning`,
`config::what_is_written_is_read_back_the_same`,
`protocol::a_plugged_in_cable_is_announced_as_charging`.
By hand, on 2026-11-29: the submenu; the four styles at the display scale
in use; the setting kept across a restart and undone from the menu. On
2026-11-30: the bolt in the four styles, shown when the cable is plugged
in, already there when the program starts with the cable plugged in, gone
when it is pulled out. Not verified: the colours of a low level. A preview of every style at 16, 20, 24 and 32 pixels, for six levels
and both taskbar colours, on battery and charging, is drawn by
`probe badge FILE.bmp`.

**R27. A Windows notification warns when the headset's battery is low,
once per discharge.** It comes the first time the level is at or below the
threshold (20 % by default, `low_battery_alert` in the settings file, or
`off`), including when the program starts with a low battery. The next one
needs the level to come back at least five points above the threshold,
which takes a charge. Nothing is said while the headset charges or cannot
be reached.
Tests: `battery_alert::a_discharge_warns_once_at_the_threshold`,
`battery_alert::a_level_going_back_and_forth_around_the_threshold_warns_once`,
`battery_alert::a_charge_allows_a_new_warning_on_the_next_discharge`,
`battery_alert::a_short_charge_that_does_not_lift_the_level_does_not_warn_again`,
`battery_alert::a_program_started_on_a_low_battery_warns_at_once`,
`battery_alert::nothing_is_said_while_charging_or_away_or_when_turned_off`,
`config::mistakes_are_refused_with_their_line`.
By hand, on 2026-11-30: the notification shown once at start below the
threshold (set to 99), none above it, a value of 100 refused with its line.

**R20. "Start with Windows" adds and removes a shortcut in the Startup
folder, and nothing else.**
By hand only: adding, removing, adding again.

**R21. Only one copy runs at a time.**
By hand only.

## Updates

**R23. An update is offered only for a published version that is strictly
newer and plainly readable, and a download is installed only if it matches
its published SHA-256.**
Tests: `update::versions_are_read_with_or_without_the_tag_prefix`,
`update::anything_that_is_not_a_plain_version_is_refused`,
`update::numbers_are_compared_as_numbers_not_as_text`,
`update::the_same_or_an_older_version_is_not_an_update`,
`update::an_unreadable_answer_is_not_an_update`,
`update::sha256_matches_the_published_test_vectors`,
`update::a_download_is_accepted_only_with_its_exact_checksum`.
The HTTPS download itself is covered by three tests that need the network
and are not run by default (`cargo test -p omnivolume-win --test network --
--ignored`): a file reached through a redirection, a missing file, an
answer over the size limit.
By hand: a copy built as version 0.0.9 offered 0.1.0, replaced itself with
the published executable and restarted, with nothing left beside it.

**R24. Nothing is downloaded or installed without a click, and the check at
start can be turned off.**
By hand: the update was installed by a click on its menu line. Not
verified: turning the check off in the settings file.

## Footprint

**R22. Nothing runs while nothing changes.** Every thread is blocked on an
event. The two exceptions are a time-limited wait while a slider correction
is pending (250 ms, R9), and the ten seconds or so during which a headset
that just went missing, or a device that just appeared, is looked for (R16). The
update check runs once, on a thread that ends with it.
Five seconds after the last thing that happened, the memory not in use is
given back to Windows, in a single wake-up.
Measured from outside the process, on a release build running with
`--dry-run`, headset connected and output followed: no processor time over
60 s of rest; 14.6 MiB of working set just after start, at most 1.5 MiB
once at rest; 2.3 MiB of private memory; 7 threads. Most of the working
set at start is system libraries shared with other programs. These figures
predate the battery level (R25), which adds one thread blocked on a read
and one report sent when the headset connects.
`scripts/measure.ps1` repeats the measurement on a running copy and adds a
phase with volume changes; that phase was last measured on the proof of
concept (0.2 % of one core).
