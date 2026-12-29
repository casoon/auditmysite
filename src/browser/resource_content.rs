//! The body of a resource the page has loaded, read from the browser instead of
//! being requested a second time.

use base64::Engine as _;
use chromiumoxide::cdp::browser_protocol::page::GetResourceContentParams;
use chromiumoxide::Page;

/// The content of `url` as the main frame loaded it. `None` when the browser
/// no longer has it or it was not loaded by the main frame.
pub(crate) async fn resource_content(page: &Page, url: &str) -> Option<Vec<u8>> {
    let frame = page.mainframe().await.ok().flatten()?;
    let response = page
        .execute(GetResourceContentParams::new(frame, url))
        .await
        .ok()?;
    if response.base64_encoded {
        base64::engine::general_purpose::STANDARD
            .decode(&response.content)
            .ok()
    } else {
        Some(response.content.clone().into_bytes())
    }
}
