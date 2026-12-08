use std::{
    fmt,
    ops::{Deref, RangeBounds},
};

use regex::Regex;
use rocket::form::{self, FromFormField};
use serde::{Deserialize, Serialize};

pub mod api_tokens;
pub mod datetime;
pub mod errors;
pub mod groups;
pub mod logs;
pub mod permissions;
pub mod systems;
pub mod tags;

#[derive(Debug, sqlx::Type, Serialize, Deserialize, Clone, Copy)]
#[sqlx(transparent)]
#[serde(transparent)]
pub struct TrimmedStr<'v>(&'v str);

#[rocket::async_trait]
impl<'v> FromFormField<'v> for TrimmedStr<'v> {
    fn from_value(field: form::ValueField<'v>) -> form::Result<'v, Self> {
        Ok(Self(field.value.trim()))
    }
}

impl<'v> Deref for TrimmedStr<'v> {
    type Target = &'v str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<'v> From<&'v str> for TrimmedStr<'v> {
    fn from(value: &'v str) -> Self {
        Self(value.trim())
    }
}

impl<'v> From<&TrimmedStr<'v>> for &'v str {
    fn from(t: &TrimmedStr<'v>) -> Self {
        **t
    }
}

impl From<TrimmedStr<'_>> for serde_json::Value {
    fn from(t: TrimmedStr) -> Self {
        (*t).into()
    }
}

impl fmt::Display for TrimmedStr<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl form::validate::Len<usize> for TrimmedStr<'_> {
    fn len(&self) -> usize {
        self.0.len()
    }

    fn len_into_u64(len: usize) -> u64 {
        len as u64
    }

    fn zero_len() -> usize {
        0
    }
}

impl PartialEq<String> for TrimmedStr<'_> {
    fn eq(&self, other: &String) -> bool {
        (self.0) == *other
    }
}

impl PartialEq<TrimmedStr<'_>> for String {
    fn eq(&self, other: &TrimmedStr) -> bool {
        *other == *self
    }
}

#[derive(sqlx::Type, Serialize, Clone, Copy, Debug)]
#[sqlx(transparent)]
#[serde(transparent)]
pub struct OptionalStr<'v>(Option<&'v str>);

#[rocket::async_trait]
impl<'v> FromFormField<'v> for OptionalStr<'v> {
    fn from_value(field: form::ValueField<'v>) -> form::Result<'v, Self> {
        let value = field.value.trim();
        if value.is_empty() {
            Ok(Self(None))
        } else {
            Ok(Self(Some(value)))
        }
    }

    fn default() -> Option<Self> {
        Some(OptionalStr(None))
    }
}

impl<'v> Deref for OptionalStr<'v> {
    type Target = Option<&'v str>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<'v> From<&OptionalStr<'v>> for Option<&'v str> {
    fn from(t: &OptionalStr<'v>) -> Self {
        **t
    }
}

impl From<OptionalStr<'_>> for serde_json::Value {
    fn from(t: OptionalStr) -> Self {
        (*t).into()
    }
}

fn valid_slug<'v, T: Into<&'v str>>(s: T) -> form::Result<'v, ()> {
    let re = Regex::new("^[a-z0-9]+(-[a-z0-9]+)*$").unwrap();

    if re.is_match(s.into()) {
        Ok(())
    } else {
        Err(form::Error::validation("invalid slug").into())
    }
}

fn valid_domain<'v, T: Into<&'v str>>(s: T) -> form::Result<'v, ()> {
    let re = Regex::new("^[-a-z0-9]+\\.[a-z]+$").unwrap();

    if re.is_match(s.into()) {
        Ok(())
    } else {
        Err(form::Error::validation("invalid domain").into())
    }
}

pub(crate) fn username_is_valid(username: &str) -> bool {
    let re = Regex::new("^[a-z0-9]{2,}$").unwrap();

    re.is_match(username)
}

fn valid_username<'v, T: Into<&'v str>>(s: T) -> form::Result<'v, ()> {
    if username_is_valid(s.into()) {
        Ok(())
    } else {
        Err(form::Error::validation("invalid username").into())
    }
}

fn option_len<'v, V, L, R>(opt: &Option<V>, range: R) -> form::Result<'v, ()>
where
    V: form::validate::Len<L>,
    L: Copy + PartialOrd,
    R: RangeBounds<L>,
{
    if let Some(inner) = opt {
        form::validate::len(inner, range)
    } else {
        Ok(())
    }
}
