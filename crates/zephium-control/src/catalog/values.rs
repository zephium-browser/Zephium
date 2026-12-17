use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Deserializer, Serialize};
use std::{borrow::Cow, path::Path};

macro_rules! string_type {
    ($name:ident, $min:literal, $max:literal, $pattern:literal, $check:expr) => {
        #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
        #[serde(try_from = "String")]
        #[schemars(!try_from)]
        pub struct $name(
            #[schemars(length(min = $min, max = $max), regex(pattern = $pattern))] String,
        );

        impl TryFrom<String> for $name {
            type Error = &'static str;
            fn try_from(value: String) -> Result<Self, Self::Error> {
                let len = value.chars().count();
                if ($min..=$max).contains(&len) && ($check)(&value) {
                    Ok(Self(value))
                } else {
                    Err("Invalid value")
                }
            }
        }
        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
    };
}
fn any(_: &str) -> bool {
    true
}
string_type!(
    Id,
    4,
    26,
    "^[0-9A-HJKMNP-TV-Za-hjkmnp-tv-z]{4,26}$",
    |s: &str| s
        .bytes()
        .all(|b| b"0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(&b.to_ascii_uppercase()))
        && (s.len() < 26 || s.as_bytes()[0] <= b'7')
);
string_type!(Title, 1, 200, "^[\\s\\S]*$", any);
string_type!(Next, 0, 280, "^[^\\r\\n]*$", trimmed_line);
string_type!(TaskTitle, 1, 1024, "^[\\s\\S]+$", |s: &str| s.len() <= 1024
    && !s.trim().is_empty()
    && !s.contains('\0'));
string_type!(HomeName, 1, 1024, "^[^\\r\\n]+$", |s: &str| s.len() <= 1024
    && trimmed_line(s));
string_type!(ProjectGoal, 0, 1024, "^[^\\r\\n]*$", |s: &str| s.len()
    <= 1024
    && !s.chars().any(char::is_control));
string_type!(ScheduleText, 1, 128, "^[^\\r\\n]+$", |s: &str| s.len()
    <= 128
    && trimmed_line(s));
string_type!(CaptureText, 1, 2000, "^[\\s\\S]+$", |s: &str| s.len()
    <= 2000
    && !s.contains('\0')
    && s.lines().next().is_some_and(|line| !line.trim().is_empty()));
string_type!(TaskNotes, 0, 16384, "^[\\s\\S]*$", |s: &str| s.len()
    <= 16384
    && !s.contains('\0'));
string_type!(CommentText, 1, 4000, "^[\\s\\S]+$", |s: &str| s.len()
    <= 4000
    && !s.contains('\0')
    && !s.trim().is_empty());
string_type!(LinkUrl, 1, 4096, "^[Hh][Tt][Tt][Pp][Ss]?://", |s: &str| {
    s.len() <= 4096
        && trimmed_line(s)
        && s.split_once("://").is_some_and(|(scheme, _)| {
            scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
        })
        && url::Url::parse(s).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.has_host()
                && url.username().is_empty()
                && url.password().is_none()
        })
});

fn trimmed_line(s: &str) -> bool {
    s.trim() == s && !s.chars().any(char::is_control)
}
string_type!(Cursor, 1, 1024, "^[\\s\\S]*$", any);
string_type!(PageText, 1, 4096, "^[^\\u0000]+$", |s: &str| s.len()
    <= 4096
    && !s.contains('\0'));
string_type!(FillText, 0, 4096, "^[^\\u0000]*$", |s: &str| s.len()
    <= 4096
    && !s.contains('\0'));
string_type!(ElementRef, 3, 7, "^@e[1-9][0-9]{0,4}$", |s: &str| {
    s.strip_prefix("@e").is_some_and(|id| {
        !id.starts_with('0') && id.bytes().all(|b| b.is_ascii_digit()) && id.parse::<u16>().is_ok()
    })
});
string_type!(NoteText, 0, 65536, "^[\\s\\S]*$", |s: &str| s.len()
    <= 65536);
string_type!(Message, 0, 16384, "^[\\s\\S]*$", |s: &str| s.len() <= 16384);
string_type!(ItemText, 0, 4096, "^[\\s\\S]*$", |s: &str| s.len() <= 4096);
string_type!(Date, 10, 10, "^[0-9]{4}-[0-9]{2}-[0-9]{2}$", |s: &str| {
    time::Date::parse(s, time::macros::format_description!("[year]-[month]-[day]")).is_ok()
});
string_type!(
    Provider,
    3,
    128,
    "^(codex|claude|acp:[a-zA-Z0-9_.-]+)$",
    |s: &str| matches!(s, "codex" | "claude")
        || s.strip_prefix("acp:").is_some_and(|id| !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)))
);
string_type!(Folder, 1, 32767, "^[\\s\\S]*$", |s: &str| Path::new(s)
    .is_absolute()
    && !s.contains('\0'));
string_type!(
    NavigationUrl,
    1,
    16384,
    "^([Hh][Tt][Tt][Pp][Ss]?|[Aa][Bb][Oo][Uu][Tt]):",
    |s: &str| {
        !s.chars().any(char::is_control)
            && s.trim() == s
            && url::Url::parse(s).is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "about"))
    }
);

#[derive(Clone, Debug, Serialize)]
#[serde(transparent)]
pub struct Count<const MAX: u32, const DEFAULT: u32>(pub u32);
impl<const M: u32, const D: u32> Default for Count<M, D> {
    fn default() -> Self {
        Self(D)
    }
}
impl<'de, const M: u32, const D: u32> Deserialize<'de> for Count<M, D> {
    fn deserialize<T: Deserializer<'de>>(d: T) -> Result<Self, T::Error> {
        let n = u32::deserialize(d)?;
        if (1..=M).contains(&n) {
            Ok(Self(n))
        } else {
            Err(serde::de::Error::custom("Invalid count"))
        }
    }
}
impl<const M: u32, const D: u32> JsonSchema for Count<M, D> {
    fn schema_name() -> Cow<'static, str> {
        format!("Count{M}Default{D}").into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        schemars::json_schema!({"type":"integer","minimum":1,"maximum":M,"default":D})
    }
}
#[derive(Clone, Debug, Default, Serialize)]
#[serde(untagged)]
pub enum DueChange {
    #[default]
    Unchanged,
    Set(Option<ScheduleText>),
}
impl DueChange {
    pub fn unchanged(&self) -> bool {
        matches!(self, Self::Unchanged)
    }
}
impl<'de> Deserialize<'de> for DueChange {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Option::<ScheduleText>::deserialize(d).map(Self::Set)
    }
}

#[derive(Clone, Debug)]
pub struct True;
impl Serialize for True {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(true)
    }
}
impl<'de> Deserialize<'de> for True {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        if bool::deserialize(d)? {
            Ok(True)
        } else {
            Err(serde::de::Error::custom("Expected true"))
        }
    }
}
impl JsonSchema for True {
    fn schema_name() -> Cow<'static, str> {
        "True".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        schemars::json_schema!({"const":true,"type":"boolean"})
    }
}

impl Id {
    pub fn resolve<'a>(
        &self,
        profile_ids: impl IntoIterator<Item = &'a str>,
    ) -> Result<&'a str, crate::wire::Error> {
        use crate::wire::Error;
        let mut matches = profile_ids.into_iter().filter(|id| {
            id.len() == 26
                && ulid::Ulid::from_string(id).is_ok()
                && id
                    .get(..self.0.len())
                    .is_some_and(|p| p.eq_ignore_ascii_case(&self.0))
        });
        let first = matches.next().ok_or(Error::NotFound)?;
        let Some(second) = matches.next() else {
            return Ok(first);
        };
        let candidates = [first, second]
            .into_iter()
            .chain(matches)
            .take(100)
            .map(str::to_owned)
            .collect();
        Err(Error::Ambiguous { candidates })
    }
}
