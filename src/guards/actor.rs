use std::borrow::Cow;

use crate::guards::{api::consumer::ApiConsumer, user::User};

#[derive(Clone)]
pub enum Actor {
    User(User),
    Api(ApiConsumer),
}

impl Actor {
    pub fn key(&self) -> Cow<'_, str> {
        match self {
            Self::User(user) => Cow::Borrowed(user.username()),
            Self::Api(api) => Cow::Owned(api.api_token_id.to_string()),
        }
    }
}
