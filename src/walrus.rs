use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobObject {
    pub id: String,
    pub stored_epoch: u64,
    pub size: u64,
    pub blob_id: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewlyCreated {
    pub blob_object: BlobObject,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlreadyCertified {
    pub blob_id: String,
    pub event: serde_json::Value,
    pub end_epoch: u64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WalrusResponse {
    NewlyCreated {
        #[serde(rename = "newlyCreated")]
        newly_created: NewlyCreated,
    },
    AlreadyCertified {
        #[serde(rename = "alreadyCertified")]
        already_certified: AlreadyCertified,
    },
}

#[derive(Clone)]
pub struct WalrusClient {
    publisher_url: String,
    aggregator_url: String,
    client: reqwest::Client,
}

impl WalrusClient {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(120))
            .build()
            .unwrap();

        Self {
            publisher_url: "https://publisher.walrus-testnet.walrus.space".to_string(),
            aggregator_url: "https://aggregator.walrus-testnet.walrus.space".to_string(),
            client,
        }
    }

    /// Upload a blob of data to Walrus
    pub async fn upload_blob(&self, data: Vec<u8>, epochs: u32) -> anyhow::Result<(String, Option<String>)> {
        let url = format!("{}/v1/blobs?epochs={}", self.publisher_url, epochs);
        
        let response = self.client.put(&url)
            .body(data)
            .send()
            .await?;

        if !response.status().is_success() {
            let err_text = response.text().await?;
            return Err(anyhow::anyhow!("Walrus upload failed: {}", err_text));
        }

        let resp_json: WalrusResponse = response.json().await?;
        match resp_json {
            WalrusResponse::NewlyCreated { newly_created } => {
                Ok((newly_created.blob_object.blob_id, Some(newly_created.blob_object.id)))
            }
            WalrusResponse::AlreadyCertified { already_certified } => {
                Ok((already_certified.blob_id, None))
            }
        }
    }

    /// Download a blob from Walrus
    pub async fn download_blob(&self, blob_id: &str) -> anyhow::Result<Vec<u8>> {
        let url = format!("{}/v1/blobs/{}", self.aggregator_url, blob_id);
        
        let response = self.client.get(&url)
            .send()
            .await?;

        if !response.status().is_success() {
            return Err(anyhow::anyhow!("Walrus download failed with status: {}", response.status()));
        }

        let data = response.bytes().await?;
        Ok(data.to_vec())
    }
}
