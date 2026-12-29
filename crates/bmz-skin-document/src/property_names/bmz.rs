//! BMZ extension property names. Kept apart from the generated beatoraja tables.

use crate::SkinLaneValue;
use bmz_core::lane::{LANE_COUNT, Lane};

use super::PropertyFamily;
use crate::{
    SKIN_OPTION_BMZ_CHART_MISS_TEXT_ACTIVE, SKIN_OPTION_BMZ_CHART_TEXT_VISIBLE,
    SKIN_OPTION_BMZ_DIFFICULTY_TABLES_VISIBLE, SKIN_OPTION_BMZ_FRONT_ITEM_AVAILABLE_BASE,
    SKIN_OPTION_BMZ_FRONT_ITEM_SELECTED_BASE, SKIN_OPTION_BMZ_FRONT_MODE_SELECT,
    SKIN_OPTION_BMZ_FRONT_NOTICE_VISIBLE, SKIN_OPTION_BMZ_FRONT_TITLE,
    SKIN_OPTION_BMZ_GHOST2_ACTIVE, SKIN_OPTION_BMZ_GHOST3_ACTIVE,
    SKIN_OPTION_BMZ_PLAY_IR_AVAILABLE, SKIN_OPTION_BMZ_PLAY_IR_EMPTY,
    SKIN_OPTION_BMZ_PLAY_IR_PROVISIONAL, SKIN_OPTION_BMZ_PLAY_IR_STATE_FAILED,
    SKIN_OPTION_BMZ_PLAY_IR_STATE_LOADING, SKIN_OPTION_BMZ_PLAY_IR_STATE_OFF,
    SKIN_OPTION_BMZ_PLAY_IR_STATE_READY, SKIN_OPTION_BMZ_PLAY_IR_TRUNCATED,
    SKIN_OPTION_BMZ_SYSTEM_MESSAGE_VISIBLE, SKIN_REF_BMZ_BGA_HEIGHT, SKIN_REF_BMZ_BGA_WIDTH,
    SKIN_REF_BMZ_FRONT_CURSOR, SKIN_REF_BMZ_FRONT_ITEM_COUNT, SKIN_REF_BMZ_FRONT_STAGE,
    SKIN_REF_BMZ_GHOST2_DIFF, SKIN_REF_BMZ_GHOST2_EX, SKIN_REF_BMZ_GHOST2_TARGET_EX,
    SKIN_REF_BMZ_GHOST3_DIFF, SKIN_REF_BMZ_GHOST3_EX, SKIN_REF_BMZ_GHOST3_TARGET_EX,
    SKIN_REF_BMZ_LN_PRESS_JUDGE, SKIN_REF_BMZ_LN_PRESS_JUDGE_2P, SKIN_REF_BMZ_PLAY_IR_ERROR,
    SKIN_REF_BMZ_PLAY_IR_RANK, SKIN_REF_BMZ_PLAY_IR_ROWS, SKIN_REF_BMZ_PLAY_IR_STATE,
    SKIN_REF_BMZ_PLAY_IR_TOTAL, SKIN_REF_BMZ_SELECT_MODE_INDEX, SKIN_REF_BMZ_SETTING_MENU_CHOICE,
    SKIN_REF_BMZ_SETTING_MENU_CHOICES, SKIN_REF_BMZ_SETTING_MENU_COUNT,
    SKIN_REF_BMZ_SETTING_MENU_EDITABLE, SKIN_REF_BMZ_SETTING_MENU_INDEX,
    SKIN_REF_BMZ_SKIN_PROFILE_CHANGED, SKIN_REF_BMZ_SKIN_PROFILE_CONTENTS,
    SKIN_REF_BMZ_SKIN_PROFILE_CONTENTS_1, SKIN_REF_BMZ_SKIN_PROFILE_COUNT,
    SKIN_REF_BMZ_SKIN_PROFILE_INDEX, SKIN_REF_BMZ_SKIN_PROFILE_IR, SKIN_REF_BMZ_TARGET_LIST_COUNT,
    SKIN_REF_BMZ_TARGET_LIST_INDEX, SKIN_TEXT_BMZ_CHART_MISS_TEXT, SKIN_TEXT_BMZ_CHART_TEXT,
    SKIN_TEXT_BMZ_DIFFICULTY_TABLE_1, SKIN_TEXT_BMZ_DIFFICULTY_TABLES_TEXT,
    SKIN_TEXT_BMZ_FRONT_HEADING, SKIN_TEXT_BMZ_FRONT_HINT,
    SKIN_TEXT_BMZ_FRONT_ITEM_DESCRIPTION_BASE, SKIN_TEXT_BMZ_FRONT_ITEM_LABEL_BASE,
    SKIN_TEXT_BMZ_FRONT_ITEM_STATUS_BASE, SKIN_TEXT_BMZ_FRONT_NOTICE,
    SKIN_TEXT_BMZ_FRONT_PRESS_ANY, SKIN_TEXT_BMZ_FRONT_VERSION, SKIN_TEXT_BMZ_GHOST2_NAME,
    SKIN_TEXT_BMZ_GHOST3_NAME, SKIN_TEXT_BMZ_PLAY_IR_MESSAGE, SKIN_TEXT_BMZ_SKIN_PROFILE,
    SKIN_TEXT_BMZ_SKIN_PROFILE_1, SKIN_TEXT_BMZ_SYSTEM_MESSAGE,
};

const INTEGER_NAMES: &[(&str, i32)] = &[
    ("bmz_select_mode_index", SKIN_REF_BMZ_SELECT_MODE_INDEX),
    ("bmz_play_ir_rank", SKIN_REF_BMZ_PLAY_IR_RANK),
    ("bmz_play_ir_total", SKIN_REF_BMZ_PLAY_IR_TOTAL),
    ("bmz_play_ir_state", SKIN_REF_BMZ_PLAY_IR_STATE),
    ("bmz_play_ir_error", SKIN_REF_BMZ_PLAY_IR_ERROR),
    ("bmz_play_ir_rows", SKIN_REF_BMZ_PLAY_IR_ROWS),
    ("bmz_skin_profile_count", SKIN_REF_BMZ_SKIN_PROFILE_COUNT),
    ("bmz_skin_profile_index", SKIN_REF_BMZ_SKIN_PROFILE_INDEX),
    ("bmz_skin_profile_contents", SKIN_REF_BMZ_SKIN_PROFILE_CONTENTS),
    ("bmz_skin_profile_1_contents", SKIN_REF_BMZ_SKIN_PROFILE_CONTENTS_1),
    ("bmz_skin_profile_2_contents", SKIN_REF_BMZ_SKIN_PROFILE_CONTENTS_1 + 1),
    ("bmz_skin_profile_3_contents", SKIN_REF_BMZ_SKIN_PROFILE_CONTENTS_1 + 2),
    ("bmz_skin_profile_4_contents", SKIN_REF_BMZ_SKIN_PROFILE_CONTENTS_1 + 3),
    ("bmz_skin_profile_5_contents", SKIN_REF_BMZ_SKIN_PROFILE_CONTENTS_1 + 4),
    ("bmz_skin_profile_6_contents", SKIN_REF_BMZ_SKIN_PROFILE_CONTENTS_1 + 5),
    ("bmz_skin_profile_changed", SKIN_REF_BMZ_SKIN_PROFILE_CHANGED),
    ("bmz_skin_profile_ir", SKIN_REF_BMZ_SKIN_PROFILE_IR),
    ("bmz_setting_menu_index", SKIN_REF_BMZ_SETTING_MENU_INDEX),
    ("bmz_setting_menu_count", SKIN_REF_BMZ_SETTING_MENU_COUNT),
    ("bmz_setting_menu_choice", SKIN_REF_BMZ_SETTING_MENU_CHOICE),
    ("bmz_setting_menu_choices", SKIN_REF_BMZ_SETTING_MENU_CHOICES),
    ("bmz_setting_menu_editable", SKIN_REF_BMZ_SETTING_MENU_EDITABLE),
    ("bmz_target_list_index", SKIN_REF_BMZ_TARGET_LIST_INDEX),
    ("bmz_target_list_count", SKIN_REF_BMZ_TARGET_LIST_COUNT),
    ("bmz_ghost2_ex", SKIN_REF_BMZ_GHOST2_EX),
    ("bmz_ghost2_diff", SKIN_REF_BMZ_GHOST2_DIFF),
    ("bmz_ghost2_target_ex", SKIN_REF_BMZ_GHOST2_TARGET_EX),
    ("bmz_ghost3_ex", SKIN_REF_BMZ_GHOST3_EX),
    ("bmz_ghost3_diff", SKIN_REF_BMZ_GHOST3_DIFF),
    ("bmz_ghost3_target_ex", SKIN_REF_BMZ_GHOST3_TARGET_EX),
    ("bmz_bga_width", SKIN_REF_BMZ_BGA_WIDTH),
    ("bmz_bga_height", SKIN_REF_BMZ_BGA_HEIGHT),
    ("bmz_ln_press_judge", SKIN_REF_BMZ_LN_PRESS_JUDGE),
    ("bmz_ln_press_judge_2p", SKIN_REF_BMZ_LN_PRESS_JUDGE_2P),
    ("bmz_front_cursor", SKIN_REF_BMZ_FRONT_CURSOR),
    ("bmz_front_item_count", SKIN_REF_BMZ_FRONT_ITEM_COUNT),
    ("bmz_front_stage", SKIN_REF_BMZ_FRONT_STAGE),
];

const LANE_SUFFIXES: [&str; LANE_COUNT] = [
    "scratch",
    "key1",
    "key2",
    "key3",
    "key4",
    "key5",
    "key6",
    "key7",
    "key8",
    "key9",
    "key10",
    "key11",
    "key12",
    "key13",
    "key14",
    "scratch2",
    "key15",
    "key16",
    "key17",
    "key18",
    "key19",
    "key20",
    "key21",
    "key22",
    "key23",
    "key24",
    "key25",
    "key26",
    "key27",
    "key28",
    "key29",
    "key30",
    "key31",
    "key32",
    "key33",
    "key34",
    "key35",
    "key36",
    "key37",
    "key38",
    "key39",
    "key40",
    "key41",
    "key42",
    "key43",
    "key44",
    "key45",
    "key46",
    "key47",
    "key48",
    "wheelup",
    "wheeldown",
    "wheelup2",
    "wheeldown2",
];

const STRING_NAMES: &[(&str, i32)] = &[
    ("bmz_chart_miss_text", SKIN_TEXT_BMZ_CHART_MISS_TEXT),
    ("bmz_chart_text", SKIN_TEXT_BMZ_CHART_TEXT),
    ("bmz_system_message", SKIN_TEXT_BMZ_SYSTEM_MESSAGE),
    ("bmz_ghost2_name", SKIN_TEXT_BMZ_GHOST2_NAME),
    ("bmz_ghost3_name", SKIN_TEXT_BMZ_GHOST3_NAME),
    ("bmz_play_ir_message", SKIN_TEXT_BMZ_PLAY_IR_MESSAGE),
    ("bmz_skin_profile", SKIN_TEXT_BMZ_SKIN_PROFILE),
    ("bmz_skin_profile_1", SKIN_TEXT_BMZ_SKIN_PROFILE_1),
    ("bmz_skin_profile_2", SKIN_TEXT_BMZ_SKIN_PROFILE_1 + 1),
    ("bmz_skin_profile_3", SKIN_TEXT_BMZ_SKIN_PROFILE_1 + 2),
    ("bmz_skin_profile_4", SKIN_TEXT_BMZ_SKIN_PROFILE_1 + 3),
    ("bmz_skin_profile_5", SKIN_TEXT_BMZ_SKIN_PROFILE_1 + 4),
    ("bmz_skin_profile_6", SKIN_TEXT_BMZ_SKIN_PROFILE_1 + 5),
    ("bmz_front_version", SKIN_TEXT_BMZ_FRONT_VERSION),
    ("bmz_front_notice", SKIN_TEXT_BMZ_FRONT_NOTICE),
    ("bmz_front_press_any", SKIN_TEXT_BMZ_FRONT_PRESS_ANY),
    ("bmz_front_hint", SKIN_TEXT_BMZ_FRONT_HINT),
    ("bmz_front_heading", SKIN_TEXT_BMZ_FRONT_HEADING),
    ("bmz_difficulty_tables_text", SKIN_TEXT_BMZ_DIFFICULTY_TABLES_TEXT),
    ("bmz_difficulty_table_1", SKIN_TEXT_BMZ_DIFFICULTY_TABLE_1),
    ("bmz_difficulty_table_2", SKIN_TEXT_BMZ_DIFFICULTY_TABLE_1 + 1),
    ("bmz_difficulty_table_3", SKIN_TEXT_BMZ_DIFFICULTY_TABLE_1 + 2),
    ("bmz_difficulty_table_4", SKIN_TEXT_BMZ_DIFFICULTY_TABLE_1 + 3),
    ("bmz_difficulty_table_5", SKIN_TEXT_BMZ_DIFFICULTY_TABLE_1 + 4),
    ("bmz_difficulty_table_6", SKIN_TEXT_BMZ_DIFFICULTY_TABLE_1 + 5),
    ("bmz_difficulty_table_7", SKIN_TEXT_BMZ_DIFFICULTY_TABLE_1 + 6),
    ("bmz_difficulty_table_8", SKIN_TEXT_BMZ_DIFFICULTY_TABLE_1 + 7),
    ("bmz_difficulty_table_9", SKIN_TEXT_BMZ_DIFFICULTY_TABLE_1 + 8),
    ("bmz_difficulty_table_10", SKIN_TEXT_BMZ_DIFFICULTY_TABLE_1 + 9),
];

const BOOLEAN_NAMES: &[(&str, i32)] = &[
    ("bmz_chart_miss_text_active", SKIN_OPTION_BMZ_CHART_MISS_TEXT_ACTIVE),
    ("bmz_chart_text_visible", SKIN_OPTION_BMZ_CHART_TEXT_VISIBLE),
    ("bmz_system_message_visible", SKIN_OPTION_BMZ_SYSTEM_MESSAGE_VISIBLE),
    ("bmz_play_ir_available", SKIN_OPTION_BMZ_PLAY_IR_AVAILABLE),
    ("bmz_play_ir_state_off", SKIN_OPTION_BMZ_PLAY_IR_STATE_OFF),
    ("bmz_play_ir_state_loading", SKIN_OPTION_BMZ_PLAY_IR_STATE_LOADING),
    ("bmz_play_ir_state_ready", SKIN_OPTION_BMZ_PLAY_IR_STATE_READY),
    ("bmz_play_ir_state_failed", SKIN_OPTION_BMZ_PLAY_IR_STATE_FAILED),
    ("bmz_play_ir_provisional", SKIN_OPTION_BMZ_PLAY_IR_PROVISIONAL),
    ("bmz_play_ir_truncated", SKIN_OPTION_BMZ_PLAY_IR_TRUNCATED),
    ("bmz_play_ir_empty", SKIN_OPTION_BMZ_PLAY_IR_EMPTY),
    ("bmz_ghost2_active", SKIN_OPTION_BMZ_GHOST2_ACTIVE),
    ("bmz_ghost3_active", SKIN_OPTION_BMZ_GHOST3_ACTIVE),
    ("bmz_difficulty_tables_visible", SKIN_OPTION_BMZ_DIFFICULTY_TABLES_VISIBLE),
    ("bmz_front_title", SKIN_OPTION_BMZ_FRONT_TITLE),
    ("bmz_front_mode_select", SKIN_OPTION_BMZ_FRONT_MODE_SELECT),
    ("bmz_front_notice_visible", SKIN_OPTION_BMZ_FRONT_NOTICE_VISIBLE),
];

/// `bmz_front_item_<n>_<property>` (`n` = 1..=8). Returns the id of that item's property.
fn resolve_front_item(family: PropertyFamily, name: &str) -> Option<i32> {
    let rest = name.strip_prefix("bmz_front_item_")?;
    let (number, property) = rest.split_once('_')?;
    let index = number.parse::<usize>().ok()?.checked_sub(1)?;
    if index >= crate::SKIN_FRONT_ITEM_COUNT {
        return None;
    }
    let base = match (family, property) {
        (PropertyFamily::String, "label") => SKIN_TEXT_BMZ_FRONT_ITEM_LABEL_BASE,
        (PropertyFamily::String, "description") => SKIN_TEXT_BMZ_FRONT_ITEM_DESCRIPTION_BASE,
        (PropertyFamily::String, "status") => SKIN_TEXT_BMZ_FRONT_ITEM_STATUS_BASE,
        (PropertyFamily::Boolean, "available") => SKIN_OPTION_BMZ_FRONT_ITEM_AVAILABLE_BASE,
        (PropertyFamily::Boolean, "selected") => SKIN_OPTION_BMZ_FRONT_ITEM_SELECTED_BASE,
        _ => return None,
    };
    Some(base + index as i32)
}

pub(super) fn resolve(family: PropertyFamily, name: &str) -> Option<i32> {
    if let Some(lane_property) = name.strip_prefix("bmz_lane_") {
        let (property, lane) = lane_property.rsplit_once('_')?;
        let value = match (family, property) {
            (PropertyFamily::Integer, "notes") => SkinLaneValue::Notes,
            (PropertyFamily::Integer | PropertyFamily::String, "rank") => SkinLaneValue::Rank,
            (PropertyFamily::String, "ex_rate") => SkinLaneValue::ExRate,
            (PropertyFamily::Integer, "bp") => SkinLaneValue::Bp,
            _ => return None,
        };
        return LANE_SUFFIXES
            .iter()
            .position(|&suffix| suffix == lane)
            .map(|index| value.id(Lane::ALL[index]));
    }
    if let Some(id) = resolve_front_item(family, name) {
        return Some(id);
    }
    let table = match family {
        PropertyFamily::Integer => INTEGER_NAMES,
        PropertyFamily::String => STRING_NAMES,
        PropertyFamily::Boolean => BOOLEAN_NAMES,
        _ => return None,
    };
    table.iter().find(|(key, _)| *key == name).map(|(_, id)| *id)
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::{BOOLEAN_NAMES, INTEGER_NAMES, STRING_NAMES};

    #[test]
    fn resolves_difficulty_table_property_names() {
        assert_eq!(
            resolve_property_name(PropertyFamily::String, "bmz_difficulty_tables_text"),
            Some(20_400)
        );
        for slot in 1..=10 {
            assert_eq!(
                resolve_property_name(
                    PropertyFamily::String,
                    &format!("bmz_difficulty_table_{slot}")
                ),
                Some(20_400 + slot)
            );
        }
        assert_eq!(
            resolve_property_name(PropertyFamily::Boolean, "bmz_difficulty_tables_visible"),
            Some(20_411)
        );
    }

    #[test]
    fn resolves_play_ir_ranking_and_ghost_names() {
        for (family, name, id) in [
            (PropertyFamily::Integer, "bmz_play_ir_rank", 20_700),
            (PropertyFamily::Integer, "bmz_play_ir_total", 20_701),
            (PropertyFamily::Integer, "bmz_play_ir_state", 20_702),
            (PropertyFamily::Integer, "bmz_play_ir_error", 20_703),
            (PropertyFamily::Integer, "bmz_play_ir_rows", 20_704),
            (PropertyFamily::String, "bmz_play_ir_message", 20_702),
            (PropertyFamily::Boolean, "bmz_play_ir_state_off", 20_703),
            (PropertyFamily::Boolean, "bmz_play_ir_state_loading", 20_704),
            (PropertyFamily::Boolean, "bmz_play_ir_state_ready", 20_705),
            (PropertyFamily::Boolean, "bmz_play_ir_state_failed", 20_706),
            (PropertyFamily::Boolean, "bmz_play_ir_provisional", 20_707),
            (PropertyFamily::Boolean, "bmz_play_ir_truncated", 20_708),
            (PropertyFamily::Boolean, "bmz_play_ir_empty", 20_709),
            (PropertyFamily::Integer, "bmz_ghost2_ex", 20_710),
            (PropertyFamily::Integer, "bmz_ghost2_diff", 20_711),
            (PropertyFamily::Integer, "bmz_ghost2_target_ex", 20_712),
            (PropertyFamily::Integer, "bmz_ghost3_ex", 20_720),
            (PropertyFamily::Integer, "bmz_ghost3_diff", 20_721),
            (PropertyFamily::Integer, "bmz_ghost3_target_ex", 20_722),
            (PropertyFamily::String, "bmz_ghost2_name", 20_700),
            (PropertyFamily::String, "bmz_ghost3_name", 20_701),
            (PropertyFamily::Boolean, "bmz_play_ir_available", 20_700),
            (PropertyFamily::Boolean, "bmz_ghost2_active", 20_701),
            (PropertyFamily::Boolean, "bmz_ghost3_active", 20_702),
        ] {
            assert_eq!(resolve_property_name(family, name), Some(id), "{name}");
            assert_eq!(resolve_beatoraja_property_name(family, name), None, "{name}");
        }
    }

    #[test]
    fn bmz_names_are_family_scoped_and_do_not_shadow_beatoraja_names() {
        for (family, table) in [
            (PropertyFamily::Integer, INTEGER_NAMES),
            (PropertyFamily::String, STRING_NAMES),
            (PropertyFamily::Boolean, BOOLEAN_NAMES),
        ] {
            for &(name, id) in table {
                assert!(name.starts_with("bmz_"), "{name}");
                assert_eq!(resolve_beatoraja_property_name(family, name), None, "{name}");
                assert_eq!(resolve_property_name(family, name), Some(id), "{name}");
            }
        }
        for (family, property, base) in [
            (PropertyFamily::Integer, "notes", crate::SKIN_REF_BMZ_LANE_NOTES_BASE),
            (PropertyFamily::Integer, "rank", crate::SKIN_REF_BMZ_LANE_RANK_BASE),
            (PropertyFamily::String, "rank", crate::SKIN_REF_BMZ_LANE_RANK_BASE),
            (PropertyFamily::String, "ex_rate", crate::SKIN_TEXT_BMZ_LANE_EX_RATE_BASE),
            (PropertyFamily::Integer, "bp", crate::SKIN_REF_BMZ_LANE_BP_BASE),
        ] {
            for (index, suffix) in super::LANE_SUFFIXES.iter().enumerate() {
                let name = format!("bmz_lane_{property}_{suffix}");
                assert_eq!(resolve_beatoraja_property_name(family, &name), None);
                let id = resolve_property_name(family, &name).unwrap();
                if index < bmz_core::lane::LEGACY_LANE_COUNT {
                    assert_eq!(id, base + index as i32);
                }
                let (value, decoded) = crate::SkinLaneValue::decode(id).unwrap();
                assert_eq!(decoded, index);
                assert_eq!(value.id(bmz_core::lane::Lane::Scratch), base);
            }
        }
        assert_eq!(resolve_property_name(PropertyFamily::String, "bmz_chart_text"), Some(20_100));
        assert_eq!(
            resolve_property_name(PropertyFamily::String, "bmz_chart_miss_text"),
            Some(20_103)
        );
        assert_eq!(
            resolve_property_name(PropertyFamily::Boolean, "bmz_chart_miss_text_active"),
            Some(20_104)
        );
        assert_eq!(resolve_property_name(PropertyFamily::Integer, "bmz_chart_text"), None);
        assert_eq!(
            resolve_property_name(PropertyFamily::Integer, "bmz_select_mode_index"),
            Some(19_250)
        );
        // The beatoraja `mode` IndexType name keeps resolving to the legacy ref=11.
        assert_eq!(resolve_property_name(PropertyFamily::Index, "mode"), Some(11));
        for family in [PropertyFamily::Index, PropertyFamily::String, PropertyFamily::Boolean] {
            assert_eq!(resolve_property_name(family, "bmz_select_mode_index"), None);
        }
        assert_eq!(
            resolve_boolean_property_name("!bmz_chart_text_visible"),
            Some(ResolvedBooleanProperty { id: 20_101, negated: true })
        );
    }
}
