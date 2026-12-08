use std::sync::Mutex;

use log::*;

use crate::errors::{AppError, AppResult};

const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const USER_AGENT: &str = "hive-darkmode-client";

pub struct DarkmodeClient {
    endpoint: String,
    client: reqwest::Client,
    state: Mutex<bool>,
}

impl DarkmodeClient {
    pub async fn new(endpoint: Option<String>) -> Option<Self> {
        let darkmode = Self {
            endpoint: endpoint?,
            client: reqwest::Client::builder()
                .timeout(REQUEST_TIMEOUT)
                .user_agent(USER_AGENT)
                .build()
                .expect("failed to build darkmode reqwest client"),
            state: Mutex::new(true),
        };
        if let Err(err) = darkmode.update_state().await {
            warn!("Could not initialize Darkmode state; keeping member filtering enabled: {err}");
        }
        Some(darkmode)
    }

    pub fn get_state(&self) -> bool {
        let guard = self.state.lock().expect("poisoned");

        *guard
    }

    pub async fn update_state(&self) -> AppResult<()> {
        let result = async {
            self.client
                .get(&self.endpoint)
                .send()
                .await?
                .error_for_status()?
                .json::<bool>()
                .await
        }
        .await;

        let mut guard = self.state.lock().expect("poisoned");
        match result {
            Ok(state) => {
                *guard = state;
                info!("Setting darkmode to {state}");
                Ok(())
            }
            Err(err) => {
                *guard = true;
                Err(AppError::DarkmodeError(err))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[rocket::async_test]
    async fn unavailable_darkmode_keeps_members_hidden() {
        assert!(DarkmodeClient::new(None).await.is_none());
        let darkmode = DarkmodeClient::new(Some("not a URL".into())).await.unwrap();
        assert!(darkmode.get_state());

        *darkmode.state.lock().unwrap() = false;
        assert!(darkmode.update_state().await.is_err());
        assert!(darkmode.get_state());
    }
}
