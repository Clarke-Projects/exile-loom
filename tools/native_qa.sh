#!/usr/bin/env bash
# Full native regression matrix. All app state, windows and captures use
# disposable per-run locations. Never attach to the live desktop.
set -euo pipefail
out="${1:?pass an output directory}"
mkdir -p "$out"; out="$(cd "$out" && pwd)"
cd "$(dirname "$0")/.."
cargo test --locked --offline --workspace >"$out/rust-tests.log" 2>&1 || { cat "$out/rust-tests.log"; exit 1; }
cargo build --locked --offline -p desktop -p demon-planner-mcp >"$out/build.log" 2>&1 || { cat "$out/build.log"; exit 1; }
if grep -E '^warning:' "$out/build.log" "$out/rust-tests.log"; then
  printf '%s\\n' 'Rust compiler warnings block native promotion.' >&2
  exit 1
fi
cargo xtask verify >"$out/catalog.log" 2>&1 || { cat "$out/catalog.log"; exit 1; }
python3 tools/catalog_coverage.py >"$out/catalog-coverage.json"
cargo test --locked --offline -p demon-planner-mcp verified_catalog_exact_and_prefix -- --ignored >"$out/mcp-real-catalog.log" 2>&1 || { cat "$out/mcp-real-catalog.log"; exit 1; }
sha256sum "${CARGO_TARGET_DIR:-target}/debug/desktop" "${CARGO_TARGET_DIR:-target}/debug/demon-planner-mcp" >"$out/binaries.sha256"
tools/theme_qa.sh "$out/themes"
tmp="$(mktemp -d)"
"${XVFB:-Xvfb}" -displayfd 3 -screen 0 1280x900x24 -nolisten tcp 3>"$tmp/display" >"$tmp/xvfb.log" 2>&1 & xv=$!
trap 'kill "$xv" "${wm:-}" 2>/dev/null || true' EXIT
for i in {1..70}; do test -s "$tmp/display" && break; sleep .1; done
test -s "$tmp/display" || { cat "$tmp/xvfb.log"; exit 1; }
export DISPLAY=":$(cat "$tmp/display")" GDK_BACKEND=x11 GSK_RENDERER=cairo XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" GTK_A11Y=none GIO_USE_VFS=local GTK_THEME=Breeze-Dark G_DEBUG=fatal-warnings
run(){
  local debug="fatal-warnings"
  case "$1" in
    native_passive_*|native_builtin_passives_*|native_campaign_hub_*|native_overview_campaign_*|native_class_hub_*|native_workbench_*|native_craft_*|native_open_base_*|native_lazy_codex_and_crafting_*|native_f3_openbase_*)
      # Xvfb/Cairo can emit a duplicate-frame Gdk warning while a real tree
      # canvas or a heavy art layout (the crafting currency board) is updating.
      # This warning is reproducible on older releases and with gtk4-demo;
      # the strict scan below keeps every other toolkit warning fatal.
      debug="fatal-criticals"
      ;;
    native_equipment_keeps_source_weapon_set_and_original_rolls)
      # Known upstream GTK bug, open since 4.5 (GNOME/gtk#4446): while a
      # compressed relayout measures an internal slider gizmo it can report a
      # negative minimum ("GtkGizmo ... (slider) reported min width -2, but
      # sizes must be >= 0"). Reproduces headless with both renderers; the
      # warning is harmless and the layout is unaffected. The strict scan
      # below keeps every other toolkit warning fatal and allows only this
      # exact upstream message class.
      debug="fatal-criticals"
      ;;
  esac
  G_DEBUG="$debug" cargo test --locked --offline -p desktop "$1" -- --ignored >"$out/$1.log" 2>&1 || { cat "$out/$1.log"; exit 1; }
  grep -q '1 passed' "$out/$1.log"
  if [[ "$debug" == fatal-criticals ]] && grep -E '(Gtk|Gdk|GLib|GdkPixbuf)-(WARNING|CRITICAL)' "$out/$1.log" |
      grep -v -F 'gdk_frame_timings_submitted() called on submitted frame.' |
      grep -vE 'GtkGizmo .*reported min (width|height) -2, but sizes must be >= 0'; then
    echo "$1: unexpected toolkit warning." >&2
    exit 1
  fi
  printf '%s: OK\n' "$1"
}
for t in native_diff_swaps_rendered_slot native_workspace_and_explicit_saved_calculation_share_values native_lazy_codex_and_crafting_keep_navigation_and_first_use_state native_compare_builds_has_explicit_selections_and_is_read_only native_navigation_active_and_wrapped native_passive_widgets native_passive_canvas_clips_every_layer_to_its_allocation native_passive_undo_routes_and_marks_wiring native_passive_reset_and_route_file_actions native_passive_tree_resolves_witch_class_overrides_in_search_and_inspector native_builtin_passives_edit_in_place native_campaign_hub_matches_without_claiming_or_spending native_overview_campaign_choices_are_fixed_exclusive_and_persistent native_class_hub_portraits_and_fresh_overview_framing native_overview_character_sheet_evidence native_overview_campaign_stat_sources native_gear_tooltip_uses_exact_slot_evidence native_overview_one_page_navigation native_pob_duplicate_notice_keeps_active_workspace native_build_deletion_requires_confirmation_and_preserves_selection native_deleted_example_reopens_empty_workspace native_options_mcp_switch_and_probe native_options_and_gem_draft_entry native_capture_gems_stay_in_set_and_keep_archive_and_plan native_snapshot_has_one_skill_editor_and_keeps_reference_rolls native_skill_socket_badges_stay_round native_fork_and_replace_active_skill_and_support native_workbench_regal_endpoint native_workbench_transmute_annul_and_restore native_workbench_tiles_card_redo_history native_workbench_drop_use_orb_applies_currency native_workbench_exact_recipe_copy_undo_and_invalid_replay_preserve_scratch native_workbench_hazard_references_never_apply_or_change_scratch native_editable_draft_gear_skill_and_base_level native_equipment_editor_saves_exact_rolls_in_place native_fresh_item_socket_editor_saves_exact_ordinary_augment native_inline_runeforged_socket_count_is_not_an_unlock_and_keeps_filled_rows native_runeforged_inline_equipment_matches_html_actions native_fresh_amazon_overview_equips_offhand_and_saves_exact_roll native_bowless_quiver_and_equipment_filters native_full_monk_loadout_character_stats native_custom_character_stats_match_plant_magus_layout native_character_stats_names_unmodeled_allocated_necromantic_talisman native_skill_slots_and_spark_picker native_clickable_draft_gem_sockets_save_one_build native_draft_skill_levels_refresh_combat_subtotals_on_both_boards native_draft_spirit_budget_waits_for_explicit_activation native_shared_skill_system_crosses_attack_spell_and_persistent_builds native_shared_skill_inspector_renders_same_inputs_across_classes native_overview_and_skill_gems_share_editor_state_and_spectre_binding native_fresh_overview_shows_equipment_stats_gems_and_passive_windows native_roadmap_socket_evidence native_scoped_attribute_choice_follows_active_weapon native_manual_test_log_keeps_exact_units_and_values native_codex_class_layouts_keep_ascendancies_separate native_codex_keeps_readable_stats_visible_with_item_art native_codex_filters_and_orders_exact_item_types native_passive_diff_compares_two_saved_routes_without_rewriting native_codex_spectres_search_filter_and_select native_minions_defence_conditions_and_spectre_tab native_inspector_art_respects_source_pixels native_craft_workbench_keeps_both_panes_inside_viewport native_craft_info_window_labels_added_affix_side native_craft_board_roster_and_rules_only_note native_loot_filter_editor_and_diagnostics_report_empty_states native_f3_openbase_gate_and_feedback_probe native_use_item_reports_saved_selection_after_redraw native_open_base_reports_scratch_item_without_equipping; do run "$t"; done
# Additional filter regressions (empty-state test already runs above).
for t in \
  native_loot_filter_rule_tools_is_a_tab_not_a_popup \
  native_loot_filter_rule_list_reorders_and_deletes \
  native_loot_filter_rule_conditions_apply \
  native_loot_filter_rule_numeric_conditions_above_100_reflect_and_write_back \
  native_loot_filter_rule_continue_toggle_is_reflected_and_byte_exact \
  native_loot_filter_rule_droplevel_and_sockets_are_typed_and_reflected \
  native_loot_filter_preview_evaluates_area_level_visibility \
  native_loot_filter_retention_tier_conditions_apply_and_reflect \
  native_loot_filter_preview_optional_fields_fail_closed_until_set \
  native_loot_filter_preview_unknown_distinct_from_false_and_unset_conditions \
  native_managed_filter_requires_explicit_grant_and_can_revoke \
  native_review_build_overlay_applies_only_after_review_and_can_remove_it; do
  run "$t"
done
# The skill-trio fixes already live in the calculator. Exercise each exact
# golden through the actual native views instead of relying on ignored tests
# being counted by cargo's headless workspace run.
for t in \
  native_roster_dps_matches_both_skill_entry_points_and_the_selected_set \
  native_saved_t8_routes_checked_gear_in_both_editors_and_retains_original_item_card \
  native_spirit_support_resources_keep_command_cost_and_raw_reservation_separate; do
  run "$t"
done
run native_pob_reference_shows_active_passive_variant_only
run native_crossbow_firing_cost_is_not_replaced_by_load_action
run native_radius_jewel_preview_shows_exact_ring_and_never_saves
run native_tree_jewel_editor_saves_exact_unique_rolls_and_removes_them
run native_radius_affix_search_preserves_signed_roll_and_saved_identity
run native_disconnected_jewel_editor_requires_variant_and_protects_dependent_passives
run native_radius_recoup_uses_shared_sheet_for_each_weapon_set
run native_shared_life_recoup_tiles_keep_exact_frostguard_wearer_scope
run native_item_grant_rank_shared_without_ordinary_slot
run native_equipment_search_copies_exact_active_set_without_saving
run native_equipment_keeps_source_weapon_set_and_original_rolls
run native_blink_spirit_editor_records_one_state_for_both_weapon_sets
run native_support_picker_hides_deleted_and_converted_gems
run native_cyclone_shows_scoped_hit_without_channel_dps
run native_pob_skill_reference_shows_only_explicit_exported_activation
if [[ "${EXILE_RUN_ALL_GEAR_QA:-0}" == 1 ]]; then run native_fresh_overview_all_gear_slots_and_both_weapon_sets; fi
if [[ "${PROFILE_SWITCH_QA:-0}" == 1 ]]; then run native_full_session_profile_switching_isolated; fi
if [[ -n "${OPENBOX:-}" ]]; then
  cfg=()
  [[ -z "${OPENBOX_CONFIG:-}" ]] || cfg=(--config-file "$OPENBOX_CONFIG")
  env LD_LIBRARY_PATH="${OPENBOX_LIBDIR:-}" "$OPENBOX" "${cfg[@]}" >"$out/openbox.log" 2>&1 & wm=$!
  for i in {1..50}; do xprop -root _NET_SUPPORTING_WM_CHECK | grep -q 'window id #' && break; sleep .12; done
  xprop -root _NET_SUPPORTING_WM_CHECK | grep -q 'window id #'
  run native_titlebar_actions
else
  printf '%s\n' 'Window manager test skipped: set OPENBOX for the private display.' | tee "$out/window-manager.log"
fi

XDG_DATA_HOME="$tmp/patch-replay" run native_patch_update_is_inline_and_installs_active_catalog
if [[ "${EXILE_RUN_PORTAL_QA:-0}" == 1 ]]; then
    tools/filter_portal_qa.sh "$out/loot-filter-portal"
    EXILE_FILTER_LARGE_FIXTURE=1 tools/filter_portal_qa.sh "$out/loot-filter-portal-large"
fi
