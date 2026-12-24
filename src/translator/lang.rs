//! 统一的语言表示。
//!
//! 对外只暴露这一套语义；各翻译引擎在实现内部把 [`Lang`] 映射为自己平台的代码
//! （如百度的 `jp`、`kor`，DeepL 的 `ZH` 等），平台特有拼写不出现在这里。

use std::fmt;

/// 支持的翻译语言。
///
/// 只收录目标平台普遍支持的语言，暂不区分地区变体（中文的简繁除外，且用文字子标签表示）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lang {
    /// 简体中文（文字子标签 `Hans`）
    ZhHans,
    /// 繁体中文（文字子标签 `Hant`）
    ZhHant,
    /// 英语
    En,
    /// 日语
    Ja,
    /// 韩语
    Ko,
    /// 法语
    Fr,
    /// 德语
    De,
    /// 西班牙语
    Es,
    /// 俄语
    Ru,
    /// 葡萄牙语
    Pt,
    /// 意大利语
    It,
    /// 阿拉伯语
    Ar,
    /// 泰语
    Th,
    /// 越南语
    Vi,
    /// 印尼语
    Id,
    /// 荷兰语
    Nl,
    /// 波兰语
    Pl,
    /// 土耳其语
    Tr,
}

impl Lang {
    /// 全部受支持的语言（也是目前 Google 两个端点支持的范围）。
    pub const ALL: &'static [Lang] = &[
        Lang::ZhHans,
        Lang::ZhHant,
        Lang::En,
        Lang::Ja,
        Lang::Ko,
        Lang::Fr,
        Lang::De,
        Lang::Es,
        Lang::Ru,
        Lang::Pt,
        Lang::It,
        Lang::Ar,
        Lang::Th,
        Lang::Vi,
        Lang::Id,
        Lang::Nl,
        Lang::Pl,
        Lang::Tr,
    ];

    /// 规范代码（BCP-47 风格，如 `"zh-Hans"`、`"en"`），用于展示与日志。
    ///
    /// 中文使用文字子标签 `zh-Hans` / `zh-Hant`，只表示简繁文字，不绑定地区。
    /// 注意：这只是统一表示的规范写法，不保证等于某个平台的代码
    /// （例如 Google 用的是 `zh-CN` / `zh-TW`），平台代码由各引擎实现自行映射。
    pub const fn code(self) -> &'static str {
        match self {
            Self::ZhHans => "zh-Hans",
            Self::ZhHant => "zh-Hant",
            Self::En => "en",
            Self::Ja => "ja",
            Self::Ko => "ko",
            Self::Fr => "fr",
            Self::De => "de",
            Self::Es => "es",
            Self::Ru => "ru",
            Self::Pt => "pt",
            Self::It => "it",
            Self::Ar => "ar",
            Self::Th => "th",
            Self::Vi => "vi",
            Self::Id => "id",
            Self::Nl => "nl",
            Self::Pl => "pl",
            Self::Tr => "tr",
        }
    }

    /// 从用户输入解析语言，只在输入边界（如命令行参数）使用。
    ///
    /// - 忽略大小写与首尾空白，`_` 与 `-` 等价（`zh_cn`、`ZH-CN` 均可）
    /// - 中文按文字区分：`zh`、`zh-Hans`、`zh-CN`、`zh-SG` 等 → 简体（[`Lang::ZhHans`]）；
    ///   `zh-Hant`、`zh-TW`、`zh-HK`、`zh-MO` 等 → 繁体（[`Lang::ZhHant`]）。单独的 `zh` 按简体处理
    /// - 其他语言只看主语言子标签，如 `en-US` → 英语、`ja-JP` → 日语
    /// - 不认识或不在支持范围内的写法返回 `None`；平台特有的代码（如 `jp`、`kor`）不接受
    pub fn from_code(code: &str) -> Option<Self> {
        let normalized = code.trim().to_ascii_lowercase().replace('_', "-");
        let mut parts = normalized.split('-');
        let primary = parts.next().unwrap_or_default();
        let rest: Vec<&str> = parts.collect();

        match primary {
            "zh" => {
                if rest
                    .iter()
                    .any(|p| matches!(*p, "hant" | "tw" | "hk" | "mo"))
                {
                    Some(Self::ZhHant)
                } else if rest.is_empty() || rest.iter().any(|p| matches!(*p, "hans" | "cn" | "sg"))
                {
                    Some(Self::ZhHans)
                } else {
                    None
                }
            }
            "en" => Some(Self::En),
            "ja" => Some(Self::Ja),
            "ko" => Some(Self::Ko),
            "fr" => Some(Self::Fr),
            "de" => Some(Self::De),
            "es" => Some(Self::Es),
            "ru" => Some(Self::Ru),
            "pt" => Some(Self::Pt),
            "it" => Some(Self::It),
            "ar" => Some(Self::Ar),
            "th" => Some(Self::Th),
            "vi" => Some(Self::Vi),
            "id" => Some(Self::Id),
            "nl" => Some(Self::Nl),
            "pl" => Some(Self::Pl),
            "tr" => Some(Self::Tr),
            _ => None,
        }
    }
}

impl fmt::Display for Lang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_code_accepts_bcp47_tags_and_common_variants() {
        assert_eq!(Lang::from_code("zh-Hans"), Some(Lang::ZhHans));
        assert_eq!(Lang::from_code(" ZH-Hans "), Some(Lang::ZhHans));
        assert_eq!(Lang::from_code("zh-CN"), Some(Lang::ZhHans));
        assert_eq!(Lang::from_code("zh_cn"), Some(Lang::ZhHans));
        assert_eq!(Lang::from_code("zh"), Some(Lang::ZhHans));
        assert_eq!(Lang::from_code("zh-SG"), Some(Lang::ZhHans));
        assert_eq!(Lang::from_code("zh-Hant"), Some(Lang::ZhHant));
        assert_eq!(Lang::from_code("zh-TW"), Some(Lang::ZhHant));
        assert_eq!(Lang::from_code("zh-HK"), Some(Lang::ZhHant));
        assert_eq!(Lang::from_code("zh-MO"), Some(Lang::ZhHant));
        assert_eq!(Lang::from_code("en-US"), Some(Lang::En));
        assert_eq!(Lang::from_code("ja-JP"), Some(Lang::Ja));
        assert_eq!(Lang::from_code("PT_br"), Some(Lang::Pt));
    }

    #[test]
    fn from_code_rejects_unknown_or_provider_specific_codes() {
        assert_eq!(Lang::from_code(""), None);
        assert_eq!(Lang::from_code("   "), None);
        assert_eq!(Lang::from_code("xx"), None);
        assert_eq!(Lang::from_code("zh-xx"), None);
        // 平台特有的拼写不属于统一表示
        assert_eq!(Lang::from_code("jp"), None);
        assert_eq!(Lang::from_code("kor"), None);
        assert_eq!(Lang::from_code("fra"), None);
    }

    #[test]
    fn every_lang_round_trips_through_code() {
        for &lang in Lang::ALL {
            assert_eq!(
                Lang::from_code(lang.code()),
                Some(lang),
                "round trip failed: {lang:?}"
            );
        }
    }

    #[test]
    fn all_has_no_duplicates() {
        for (i, a) in Lang::ALL.iter().enumerate() {
            for b in &Lang::ALL[i + 1..] {
                assert_ne!(a, b, "Lang::ALL 存在重复项");
            }
        }
    }

    #[test]
    fn display_uses_canonical_code() {
        assert_eq!(Lang::ZhHans.to_string(), "zh-Hans");
        assert_eq!(Lang::ZhHant.to_string(), "zh-Hant");
        assert_eq!(Lang::En.to_string(), "en");
    }
}
