//! MD5大作战 Boss 的行动计数、展示数值与一次性垂死标记。
use crate::runtime::EntityIdx;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Md5Runtime {
    /// 已完成行动次数。
    pub turn: u32,
    /// 垂死抗争整场只能触发一次。
    pub dying_used: bool,
    /// 冗余记录拥有者。
    pub owner: Option<EntityIdx>,
    /// MD5 展示攻击（初始 100）。
    pub atk: i32,
    /// MD5 展示防御（初始 87）。
    pub def: i32,
    /// MD5 展示速度（初始 93）。
    pub spd: i32,
    /// MD5 展示技巧，千分比（初始 990 即 0.99）。
    pub acr_milli: i32,
    /// MD5 展示幸运，千分比（初始 1000 即 1.00）。
    pub luk_milli: i32,
}

impl Default for Md5Runtime {
    fn default() -> Self {
        Self {
            turn: 0,
            dying_used: false,
            owner: None,
            atk: 100,
            def: 87,
            spd: 93,
            acr_milli: 990,
            luk_milli: 1000,
        }
    }
}
