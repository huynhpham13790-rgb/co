# Truy vết yêu cầu

Cột Test ghi tên hàm test; "tay" nghĩa là mục kiểm tra tay trong [testing.md](testing.md).

| Yêu cầu | Code | Test | Quyết định |
|---|---|---|---|
| REQ-01 | `../Cargo.toml`, `../install.sh` | tay | ADR-001 |
| REQ-02 | `winkit/src/form.rs`, `winkit/src/menu.rs`, `winkit/src/files.rs`, `winkit/src/ime.rs`, `winkit/src/wm.rs`, `coide/src/ui.rs` | `radio_groups_follow_ws_group`, `register_boxes_exist`, `keyboard_navigation`, `filters_and_names`, `save_and_open_rules`, `keys_and_clicks_wait_for_the_text_before_them`, tay | ADR-001, ADR-008 |
| REQ-03 | `hercules/src/codec.rs`, `hercules/src/net.rs` | `macros_match_original`, `terminal_matches_original`, `tab_key_follows_the_original_order`, `hex`, `nvt_filter` | |
| REQ-04 | `stlink-utility/src/main.rs`, `stm32-core/src/flash.rs` | `program_erase_verify`, `option_bytes_and_write_protection`, `read_protection_erases_flash`, `find_accepts_displayed_words_and_byte_order`, `typing_a_size_waits_for_enter`, `programs_under_write_protection_then_restores_it`, `everything_on_a_real_board` | ADR-003, ADR-007 |
| REQ-05 | `stlink-utility/src/bin/ST-LINK_CLI.rs` | `arguments_follow_their_command`, `hex_roundtrip`, `srec_roundtrip` | ADR-003 |
| REQ-06 | `coide/src/model.rs`, `coide/src/xml.rs` | `new_project_matches_coide_defaults`, `components_bring_and_drop_dependencies`, `xml_keeps_unknown_parts`, `files_groups_rename` | |
| REQ-07 | `coide/src/editor.rs`, `coide/src/text.rs`, `coide/src/lex.rs` | `typing_braces_and_undo`, `search_and_indent`, `outline_like_eclipse`, `completion`, `vietnamese_input_method`, `survives_every_prefix` | |
| REQ-08 | `coide/src/build.rs` | `builds_and_rebuilds_only_what_changed`, `log_links_and_colours`, `real_f051_project_builds` | ADR-005 |
| REQ-09 | `coide/src/run.rs`, `stm32-core/src/target.rs`, `stm32-core/src/stlink_v2.rs` | `program_erase_verify`, `every_device_has_flash_algorithm`, `everything_on_a_real_board`, `version_text_and_thresholds` | ADR-003, ADR-007 |
| REQ-10 | `coide/src/debug.rs`, `coide/src/dbgui.rs`, `stm32-core/src/dwarf.rs` | `steps_follow_source_lines`, `breakpoint_stops_and_suspend_works`, `stop_in_nested_call_and_read_variables`, `svd_reads_derived_and_fields` | ADR-006 |
| REQ-11 | `stm32-core/src/sim.rs` | `runs_thumb_code`, `keeps_flash_between_runs`, `whole_program_runs` | ADR-004 |
| REQ-12 | `stm32-setup/src/main.rs`, `stm32-setup/src/db.rs` | `no_vendor_files` | ADR-002 |
| REQ-13 | `winkit/tests/docs.rs` | `module_map_is_complete`, `requirements_are_traced`, `links_work`, `guides_match_the_ui`, `cli_guide_is_complete`, `decisions_are_indexed` | |
