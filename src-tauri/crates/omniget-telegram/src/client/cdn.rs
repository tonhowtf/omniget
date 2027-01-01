use std::time::Duration;

use aes::cipher::{KeyIvInit, StreamCipher};
use aes::Aes256;
use grammers_client::grammers_tl_types as tl;
use grammers_client::Client;

type Aes256Ctr = ctr::Ctr64BE<Aes256>;

const PART_SIZE: i32 = 512 * 1024;
const CHUNK_TIMEOUT_SECS: u64 = 15;
const REUPLOAD_RETRY_LIMIT: u32 = 3;

pub async fn download_via_cdn(
    client: &Client,
    redirect: &tl::types::upload::FileCdnRedirect,
    expected_total: u64,
) -> anyhow::Result<Vec<u8>> {
    if redirect.encryption_key.len() != 32 {
        return Err(anyhow::anyhow!(
            "CDN encryption_key has wrong size: {}",
            redirect.encryption_key.len()
        ));
    }
    if redirect.encryption_iv.len() != 16 {
        return Err(anyhow::anyhow!(
            "CDN encryption_iv has wrong size: {}",
            redirect.encryption_iv.len()
        ));
    }

    super::parallel_download::ensure_auth_on_dc(client, redirect.dc_id).await?;

    let mut data: Vec<u8> = if expected_total > 0 {
        Vec::with_capacity(expected_total as usize)
    } else {
        Vec::new()
    };
    let mut offset: i64 = 0;

    let max_chunks = if expected_total > 0 {
        expected_total.div_ceil(PART_SIZE as u64).max(1) as usize + 4
    } else {
        4096
    };

    for chunk_idx in 0..max_chunks {
        if expected_total > 0 && (offset as u64) >= expected_total {
            break;
        }

        let req = tl::functions::upload::GetCdnFile {
            file_token: redirect.file_token.clone(),
            offset,
            limit: PART_SIZE,
        };

        let mut reupload_attempts = 0u32;
        let bytes = loop {
            let invoke_fut = client.invoke_in_dc(redirect.dc_id, &req);
            let resp =
                match tokio::time::timeout(Duration::from_secs(CHUNK_TIMEOUT_SECS), invoke_fut)
                    .await
                {
                    Ok(Ok(r)) => r,
                    Ok(Err(e)) => return Err(anyhow::anyhow!("upload.GetCdnFile: {}", e)),
                    Err(_) => return Err(anyhow::anyhow!("upload.GetCdnFile timed out")),
                };
            match resp {
                tl::enums::upload::CdnFile::File(f) => {
                    break f.bytes;
                }
                tl::enums::upload::CdnFile::ReuploadNeeded(reupload) => {
                    if reupload_attempts >= REUPLOAD_RETRY_LIMIT {
                        return Err(anyhow::anyhow!(
                            "upload.GetCdnFile reupload retry limit exceeded"
                        ));
                    }
                    reupload_attempts += 1;
                    tracing::warn!(
                        "[tg-cdn] reupload needed (attempt {}/{})",
                        reupload_attempts,
                        REUPLOAD_RETRY_LIMIT
                    );
                    let reupload_req = tl::functions::upload::ReuploadCdnFile {
                        file_token: redirect.file_token.clone(),
                        request_token: reupload.request_token,
                    };
                    let _ = client
                        .invoke(&reupload_req)
                        .await
                        .map_err(|e| anyhow::anyhow!("upload.ReuploadCdnFile: {}", e))?;
                }
            }
        };

        if bytes.is_empty() {
            break;
        }

        let plaintext = decrypt_cdn_chunk(
            &bytes,
            &redirect.encryption_key,
            &redirect.encryption_iv,
            offset as u64,
        )?;
        let _ = chunk_idx;

        let len = plaintext.len();
        data.extend_from_slice(&plaintext);
        offset += len as i64;

        if (len as i32) < PART_SIZE {
            break;
        }
    }

    tracing::info!(
        "[tg-cdn] downloaded {} bytes via CDN dc={}",
        data.len(),
        redirect.dc_id
    );
    Ok(data)
}

fn decrypt_cdn_chunk(
    ciphertext: &[u8],
    key: &[u8],
    base_iv: &[u8],
    offset: u64,
) -> anyhow::Result<Vec<u8>> {
    if !offset.is_multiple_of(16) {
        return Err(anyhow::anyhow!(
            "CDN chunk offset must be 16-byte aligned, got {}",
            offset
        ));
    }
    let mut iv = [0u8; 16];
    iv.copy_from_slice(base_iv);
    let increment = offset / 16;
    let inc_bytes = increment.to_be_bytes();
    let mut carry: u16 = 0;
    for (i, b) in iv.iter_mut().enumerate().rev() {
        let inc_idx = i.wrapping_sub(8);
        let inc_byte = if i >= 8 { inc_bytes[inc_idx] } else { 0 };
        let total = *b as u16 + inc_byte as u16 + carry;
        *b = total as u8;
        carry = total >> 8;
    }
    let mut cipher = Aes256Ctr::new_from_slices(key, &iv)?;
    let mut buf = ciphertext.to_vec();
    cipher.apply_keystream(&mut buf);
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::decrypt_cdn_chunk;

    #[test]
    fn decrypts_nist_sp800_38a_f5_6_at_aligned_offsets() {
        let key = [
            0x60, 0x3d, 0xeb, 0x10, 0x15, 0xca, 0x71, 0xbe, 0x2b, 0x73, 0xae, 0xf0, 0x85, 0x7d,
            0x77, 0x81, 0x1f, 0x35, 0x2c, 0x07, 0x3b, 0x61, 0x08, 0xd7, 0x2d, 0x98, 0x10, 0xa3,
            0x09, 0x14, 0xdf, 0xf4,
        ];
        let iv = [
            0xf0, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa, 0xfb, 0xfc, 0xfd,
            0xfe, 0xff,
        ];
        let ciphertext = [
            0x60, 0x1e, 0xc3, 0x13, 0x77, 0x57, 0x89, 0xa5, 0xb7, 0xa7, 0xf5, 0x04, 0xbb, 0xf3,
            0xd2, 0x28, 0xf4, 0x43, 0xe3, 0xca, 0x4d, 0x62, 0xb5, 0x9a, 0xca, 0x84, 0xe9, 0x90,
            0xca, 0xca, 0xf5, 0xc5,
        ];
        let plaintext: [u8; 32] = [
            0x6b, 0xc1, 0xbe, 0xe2, 0x2e, 0x40, 0x9f, 0x96, 0xe9, 0x3d, 0x7e, 0x11, 0x73, 0x93,
            0x17, 0x2a, 0xae, 0x2d, 0x8a, 0x57, 0x1e, 0x03, 0xac, 0x9c, 0x9e, 0xb7, 0x6f, 0xac,
            0x45, 0xaf, 0x8e, 0x51,
        ];

        assert_eq!(
            decrypt_cdn_chunk(&ciphertext, &key, &iv, 0).unwrap(),
            plaintext
        );
        assert_eq!(
            decrypt_cdn_chunk(&ciphertext[16..27], &key, &iv, 16).unwrap(),
            &plaintext[16..27]
        );
        assert!(decrypt_cdn_chunk(&ciphertext, &key, &iv, 1).is_err());
    }
}
