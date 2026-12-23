#!/usr/bin/env bash
# Verify launch and title-bar routing in a private KWin Wayland session.
set -euo pipefail
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
out="${1:?pass an output directory}"
mkdir -p "$out"; out="$(cd "$out" && pwd)"
cd "$(dirname "$0")/.."
cargo build --locked --offline -p desktop -p demon-planner-mcp > "$out/build.log" 2>&1 || { cat "$out/build.log"; exit 1; }
T="$(mktemp -d)"
cleanup() {
    local rc=$? doc="$T/run/doc"
    trap - EXIT
    # The private document portal may still be unmounting after D-Bus exits.
    # Never traverse an active FUSE mount with rm or touch the real session.
    for _ in {1..30}; do
        mountpoint -q -- "$doc" || break
        sleep .1
    done
    if mountpoint -q -- "$doc"; then
        if ! command -v fusermount3 >/dev/null || ! fusermount3 -u -- "$doc"; then
            printf 'Could not release the private QA document mount: %s\n' "$doc" >&2
            exit 1
        fi
    fi
    # Portal helpers shutting down with the private bus can finish a config
    # write after the compositor exits. Reap only this test directory.
    for _ in {1..20}; do
        if rm -rf --one-file-system -- "$T" 2>/dev/null; then
            exit "$rc"
        fi
        sleep .1
    done
    rm -rf --one-file-system -- "$T" || rc=1
    exit "$rc"
}
trap cleanup EXIT
mkdir -m 700 "$T/run"
mkdir "$T/config" "$T/data" "$T/cache" "$T/state"
export XDG_RUNTIME_DIR="$T/run" XDG_CONFIG_HOME="$T/config" XDG_DATA_HOME="$T/data" XDG_CACHE_HOME="$T/cache" XDG_STATE_HOME="$T/state"
export XDG_SESSION_TYPE=wayland WAYLAND_DISPLAY="" DISPLAY="" GTK_A11Y=none GIO_USE_VFS=local
export GTK_THEME=Breeze-Dark XDG_CURRENT_DESKTOP=KDE
ulimit -c 0
mkdir -p "$T/config/xdg-desktop-portal"
printf '[preferred]\ndefault=kde;gtk\norg.freedesktop.impl.portal.Settings=gtk\n' > "$T/config/xdg-desktop-portal/portals.conf"
if ! dbus-run-session -- bash -c '
kwin_wayland --virtual --width 1280 --height 800 --socket plannerqa \
    --no-lockscreen --no-global-shortcuts >"$1/compositor.log" 2>&1 &
K=$!
stop_compositor() {
    kill "$K" 2>/dev/null || true
    wait "$K" 2>/dev/null || true
}
trap stop_compositor EXIT
for i in {1..100}; do test -S "$XDG_RUNTIME_DIR/plannerqa" && break; sleep .1; done
test -S "$XDG_RUNTIME_DIR/plannerqa" || exit 2
export WAYLAND_DISPLAY=plannerqa GDK_BACKEND=wayland QT_QPA_PLATFORM=wayland
# Only this temporary D-Bus instance receives our temporary socket and profile.
# Never pass --systemd here; it could update the running desktop session.
dbus-update-activation-environment WAYLAND_DISPLAY DISPLAY GDK_BACKEND QT_QPA_PLATFORM XDG_RUNTIME_DIR XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME XDG_STATE_HOME XDG_CURRENT_DESKTOP XDG_SESSION_TYPE
export G_DEBUG=fatal-warnings
env -u GSK_RENDERER -u GDK_DISABLE timeout 35 "${CARGO_TARGET_DIR:-target}/debug/desktop" --smoke > "$1/default.log" 2>&1 || exit 3
grep -q "all ten pages" "$1/default.log" || exit 3
# Preserve the four-theme launch gate without requiring Xvfb or modifying
# the desktop theme. Each smoke uses its own empty disposable profile.
for theme in Breeze Breeze-Dark Adwaita Adwaita-dark; do
    theme_root=$(mktemp -d "$XDG_RUNTIME_DIR/theme-case.XXXXXX")
    mkdir -p "$theme_root"/{data,config,cache,state}
    env -u GSK_RENDERER -u GDK_DISABLE GTK_THEME="$theme" XDG_DATA_HOME="$theme_root/data" XDG_CONFIG_HOME="$theme_root/config" XDG_CACHE_HOME="$theme_root/cache" XDG_STATE_HOME="$theme_root/state" timeout 35 "${CARGO_TARGET_DIR:-target}/debug/desktop" --smoke > "$1/theme-$theme.log" 2>&1 || exit 3
    grep -q "all ten pages" "$1/theme-$theme.log" || exit 3
    if grep -Ei "GtkGizmo.*slider.*reported min|Theme parser|Gtk-CRITICAL" "$1/theme-$theme.log"; then exit 3; fi
done
env -u GSK_RENDERER -u GDK_DISABLE timeout 35 "${CARGO_TARGET_DIR:-target}/debug/desktop" --gamepad --smoke > "$1/controller-opt-in.log" 2>&1 || exit 4
grep -q "all ten pages" "$1/controller-opt-in.log" || exit 4
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_titlebar_actions -- --ignored > "$1/titlebar.log" 2>&1 || exit 5
grep -q "1 passed" "$1/titlebar.log" || exit 5
cargo test --locked --offline -p desktop native_passive_canvas_clips_every_layer_to_its_allocation -- --ignored > "$1/passive-viewport.log" 2>&1 || exit 6
grep -q "1 passed" "$1/passive-viewport.log" || exit 6
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_draft_skill_levels_refresh_combat_subtotals_on_both_boards -- --ignored > "$1/skill-gems.log" 2>&1 || exit 7
grep -q "1 passed" "$1/skill-gems.log" || exit 7
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_shared_skill_system_crosses_attack_spell_and_persistent_builds -- --ignored > "$1/shared-skills.log" 2>&1 || exit 8
grep -q "1 passed" "$1/shared-skills.log" || exit 8
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_shared_skill_inspector_renders_same_inputs_across_classes -- --ignored > "$1/skill-parity.log" 2>&1 || exit 9
grep -q "1 passed" "$1/skill-parity.log" || exit 9
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_overview_and_skill_gems_share_editor_state_and_spectre_binding -- --ignored > "$1/bind-spectre.log" 2>&1 || exit 10
grep -q "1 passed" "$1/bind-spectre.log" || exit 10
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_minion_condition_preview_recalculates_and_restores_verified_baseline -- --ignored > "$1/minion-conditions.log" 2>&1 || exit 12
grep -q "1 passed" "$1/minion-conditions.log" || exit 12
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_target_preview_requires_each_relevant_defence -- --ignored > "$1/target-preview.log" 2>&1 || exit 13
grep -q "1 passed" "$1/target-preview.log" || exit 13
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_condition_panel_snapshot_and_workspace_parity -- --ignored > "$1/condition-panel.log" 2>&1 || exit 16
grep -q "1 passed" "$1/condition-panel.log" || exit 16
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_hound_grant_shares_both_boards_without_a_gem_slot -- --ignored > "$1/hound-grant.log" 2>&1 || exit 17
grep -q "1 passed" "$1/hound-grant.log" || exit 17
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_item_grant_rank_shared_without_ordinary_slot -- --ignored > "$1/item-grant-editor.log" 2>&1 || exit 30
grep -q "1 passed" "$1/item-grant-editor.log" || exit 30
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_tree_jewel_editor_saves_exact_unique_rolls_and_removes_them -- --ignored > "$1/ordinary-jewel-editor.log" 2>&1 || exit 33
grep -q "1 passed" "$1/ordinary-jewel-editor.log" || exit 33
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_radius_affix_search_preserves_signed_roll_and_saved_identity -- --ignored > "$1/signed-radius-editor.log" 2>&1 || exit 33
grep -q "1 passed" "$1/signed-radius-editor.log" || exit 33
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_scaled_radius_effects_show_in_both_passive_inspectors -- --ignored > "$1/scaled-radius-inspectors.log" 2>&1 || exit 36
grep -q "1 passed" "$1/scaled-radius-inspectors.log" || exit 36
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_disconnected_jewel_editor_requires_variant_and_protects_dependent_passives -- --ignored > "$1/disconnected-jewel-editor.log" 2>&1 || exit 35
grep -q "1 passed" "$1/disconnected-jewel-editor.log" || exit 35
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_radius_recoup_uses_shared_sheet_for_each_weapon_set -- --ignored > "$1/radius-recoup.log" 2>&1 || exit 35
grep -q "1 passed" "$1/radius-recoup.log" || exit 35
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_shared_life_recoup_tiles_keep_exact_frostguard_wearer_scope -- --ignored > "$1/frostguard-recoup.log" 2>&1 || exit 35
grep -q "1 passed" "$1/frostguard-recoup.log" || exit 35
env GDK_DISABLE=vulkan EXILE_OVERVIEW_COMPARISON_QA_PNG="$1/overview-comparison.png" cargo test --locked --offline -p desktop native_overview_character_sheet_evidence -- --ignored > "$1/overview-comparison.log" 2>&1 || exit 34
grep -q "1 passed" "$1/overview-comparison.log" || exit 34
env GDK_DISABLE=vulkan EXILE_STATS_LAYOUT_QA_PNG="$1/stats-layout.png" cargo test --locked --offline -p desktop native_custom_character_stats_match_plant_magus_layout -- --ignored > "$1/stats-layout.log" 2>&1 || exit 34
grep -q "1 passed" "$1/stats-layout.log" || exit 34
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_fresh_overview_shows_equipment_stats_gems_and_passive_windows -- --ignored > "$1/overview-live-header.log" 2>&1 || exit 34
grep -q "1 passed" "$1/overview-live-header.log" || exit 34
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_pinned_gain_node_shows_chaos_on_both_shared_skill_boards -- --ignored > "$1/gain-matrix.log" 2>&1 || exit 18
grep -q "1 passed" "$1/gain-matrix.log" || exit 18
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_pinned_gain_condition_toggle_recomputes_and_restores -- --ignored > "$1/pinned-gain.log" 2>&1 || exit 19
grep -q "1 passed" "$1/pinned-gain.log" || exit 19
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_personal_pin_count_recomputes_and_restores -- --ignored > "$1/personal-pin-count.log" 2>&1 || exit 20
grep -q "1 passed" "$1/personal-pin-count.log" || exit 20
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_active_breaking_pin_source_selects_and_restores -- --ignored > "$1/active-breaking-pin.log" 2>&1 || exit 21
grep -q "1 passed" "$1/active-breaking-pin.log" || exit 21
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_release_one_target_debuffs_toggle_and_restore -- --ignored > "$1/release-one-target.log" 2>&1 || exit 23
grep -q "1 passed" "$1/release-one-target.log" || exit 23
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_impale_pool_entry_recalculates_and_restores -- --ignored > "$1/impale-pool.log" 2>&1 || exit 24
grep -q "1 passed" "$1/impale-pool.log" || exit 24
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_rarity_and_consumption_preview_restore_baseline -- --ignored > "$1/condition-lifecycle.log" 2>&1 || exit 25
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_corrupted_blood_event_controls_restore_baseline -- --ignored > "$1/corrupted-blood.log" 2>&1 || exit 26
grep -q "1 passed" "$1/corrupted-blood.log" || exit 26
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_victim_condition_controls_restore_baseline -- --ignored > "$1/victim-conditions.log" 2>&1 || exit 27
grep -q "1 passed" "$1/victim-conditions.log" || exit 27
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_linked_curse_sources_stay_group_scoped -- --ignored > "$1/linked-curse-sources.log" 2>&1 || exit 27
grep -q "1 passed" "$1/linked-curse-sources.log" || exit 27
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_necrotic_pool_controls_restore_baseline -- --ignored > "$1/necrotic-pool.log" 2>&1 || exit 28
grep -q "1 passed" "$1/necrotic-pool.log" || exit 28
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_surpassing_impale_branches_restore_baseline -- --ignored > "$1/surpassing-impale.log" 2>&1 || exit 29
grep -q "1 passed" "$1/surpassing-impale.log" || exit 29
grep -q "1 passed" "$1/condition-lifecycle.log" || exit 25
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_action_timing_evidence_never_claims_hit_frequency -- --ignored > "$1/action-timing.log" 2>&1 || exit 14
grep -q "1 passed" "$1/action-timing.log" || exit 14
env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop native_meta_skill_editor_validates_persists_and_removes_child -- --ignored > "$1/meta-sockets.log" 2>&1 || exit 15
grep -q "1 passed" "$1/meta-sockets.log" || exit 15
# Every filter feature runs in its own GTK process in the private Wayland
# session. Do not rely on headless ignored tests as a native acceptance gate.
for t in \
  native_filter_wizard_reviews_exact_build_targets_and_refuses_stale_draft \
  native_loot_filter_rule_sound_updates_and_refuses_custom_conflict \
  native_loot_filter_positional_custom_sound_edits \
  native_loot_filter_named_affix_condition_edit_preserves_source \
  native_loot_filter_editor_and_diagnostics_report_empty_states \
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
    env GDK_DISABLE=vulkan cargo test --locked --offline -p desktop "$t" -- --ignored > "$1/$t.log" 2>&1 || exit 22
    grep -q "1 passed" "$1/$t.log" || exit 22
done
# Patch tests require distinct empty archives/configurations. Keep the same
# private compositor but a fresh disposable XDG profile and process per test.
for t in native_patch_update_is_inline_and_installs_active_catalog native_patch_selection_rolls_back_and_reactivates_without_rewrite native_options_mcp_switch_and_probe; do
    case_root=$(mktemp -d "$XDG_RUNTIME_DIR/patch-case.XXXXXX")
    mkdir -p "$case_root/data" "$case_root/config" "$case_root/cache" "$case_root/state"
    env GDK_DISABLE=vulkan XDG_DATA_HOME="$case_root/data" XDG_CONFIG_HOME="$case_root/config" XDG_CACHE_HOME="$case_root/cache" XDG_STATE_HOME="$case_root/state" \
      cargo test --locked --offline -p desktop "$t" -- --ignored --test-threads=1 > "$1/$t.log" 2>&1 || exit 37
    grep -q "1 passed; 0 failed" "$1/$t.log" || exit 37
done
for scale in 1 2; do
    env GDK_DISABLE=vulkan GDK_SCALE="$scale" cargo test --locked --offline -p desktop native_skill_socket_badges_stay_round -- --ignored > "$1/socket-geometry-$scale.log" 2>&1 || exit 11
    grep -q "1 passed" "$1/socket-geometry-$scale.log" || exit 11
done
' _ "$out" > "$out/wayland.log" 2>&1; then
    cat "$out/default.log" "$out/controller-opt-in.log" "$out/titlebar.log" "$out/passive-viewport.log" "$out/skill-gems.log" "$out/shared-skills.log" "$out/skill-parity.log" "$out/bind-spectre.log" "$out/minion-conditions.log" "$out/target-preview.log" "$out/condition-panel.log" "$out/hound-grant.log" "$out/gain-matrix.log" "$out/action-timing.log" "$out/meta-sockets.log" "$out/socket-geometry-1.log" "$out/socket-geometry-2.log" "$out/wayland.log" 2>/dev/null || true
    exit 1
fi
echo 'Wayland: all ten pages launched on default settings; optional controller startup and native window actions passed.'

