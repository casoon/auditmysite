//! What the navigation of a viewport pass says about the page: the main
//! document's request (redirects, `Accept-Language`), the certificate of the
//! security state, the consent cookies around the banner interaction and the
//! navigation snapshot.

use std::collections::BTreeSet;

use chromiumoxide::cdp::browser_protocol::network::{
    EventRequestWillBeSent, EventRequestWillBeSentExtraInfo, ResourceType,
};
use chromiumoxide::cdp::browser_protocol::security::EventVisibleSecurityStateChanged;
use chromiumoxide::listeners::EventStream;
use chromiumoxide::Page;
use chrono::Utc;
use futures::StreamExt;

use super::super::report::{ConsentCookieSignal, ConsentPrivacySnapshot};
use crate::security::BrowserCertificateDetails;

/// What the network events of the desktop navigation say about the main
/// document: the redirects it went through (#775) and the `Accept-Language`
/// its first request carried (#1110).
pub(super) struct MainDocumentRequest {
    pub(super) redirect_chain: Vec<crate::audit::RedirectHop>,
    pub(super) accept_language: Option<String>,
}

impl MainDocumentRequest {
    pub(super) fn unobserved() -> Self {
        Self {
            redirect_chain: Vec::new(),
            accept_language: None,
        }
    }
}

/// Reads the main document's request from the network events of the desktop
/// navigation. The first `Document` request is the navigation itself; each
/// later event of the same request carrying a `redirectResponse` is one hop,
/// and that response's URL is the redirecting side. Frames load their own
/// `Document` requests under other ids and are ignored.
///
/// `Accept-Language` is added by the browser process after the renderer built
/// the request, so it is not in `requestWillBeSent` but in the
/// `requestWillBeSentExtraInfo` of the same request id; the first one is the
/// request as sent before any redirect.
pub(super) async fn drain_main_document_request(
    events: &mut EventStream<EventRequestWillBeSent>,
    extra_events: Option<&mut EventStream<EventRequestWillBeSentExtraInfo>>,
) -> MainDocumentRequest {
    use futures::StreamExt;
    let wait = std::time::Duration::from_millis(50);
    let mut navigation = None;
    let mut out = MainDocumentRequest::unobserved();
    while let Ok(Some(event)) = tokio::time::timeout(wait, events.next()).await {
        if event.r#type != Some(ResourceType::Document) {
            continue;
        }
        let id = navigation.get_or_insert_with(|| event.request_id.clone());
        if *id != event.request_id {
            continue;
        }
        if let Some(response) = &event.redirect_response {
            out.redirect_chain.push(crate::audit::RedirectHop {
                url: response.url.clone(),
                status: u16::try_from(response.status).unwrap_or(0),
            });
        }
    }
    let (Some(navigation), Some(extra_events)) = (navigation, extra_events) else {
        return out;
    };
    while let Ok(Some(extra)) = tokio::time::timeout(wait, extra_events.next()).await {
        if extra.request_id == navigation {
            out.accept_language = extra
                .headers
                .inner()
                .as_object()
                .and_then(|headers| {
                    headers
                        .iter()
                        .find(|(name, _)| name.eq_ignore_ascii_case("accept-language"))
                })
                .and_then(|(_, value)| value.as_str())
                .map(str::to_string);
            break;
        }
    }
    out
}

pub(super) async fn collect_certificate_details(
    events: &mut Option<EventStream<EventVisibleSecurityStateChanged>>,
) -> Option<BrowserCertificateDetails> {
    // The first state change of a navigation often carries no certificate yet
    // (state still "unknown"); wait for the one that does, within the bound.
    let stream = events.as_mut()?;
    let event = tokio::time::timeout(std::time::Duration::from_millis(750), async {
        while let Some(event) = stream.next().await {
            if event
                .visible_security_state
                .certificate_security_state
                .is_some()
            {
                return Some(event);
            }
        }
        None
    })
    .await
    .ok()??;
    let cert = event
        .visible_security_state
        .certificate_security_state
        .as_ref()?;
    let valid_to = *cert.valid_to.inner() as i64;
    let now = Utc::now().timestamp();
    Some(BrowserCertificateDetails {
        protocol: non_empty(&cert.protocol),
        cipher: non_empty(&cert.cipher),
        subject: non_empty(&cert.subject_name),
        issuer: non_empty(&cert.issuer),
        valid_to: Some(valid_to),
        expires_in_days: Some((valid_to - now) / 86_400),
        chain_length: Some(cert.certificate.len()),
        error: cert.certificate_network_error.clone(),
        has_weak_signature: Some(cert.certificate_has_weak_signature),
        has_sha1_signature: Some(cert.certificate_has_sha1_signature),
    })
}

fn non_empty(value: &str) -> Option<String> {
    (!value.trim().is_empty()).then(|| value.to_string())
}

pub(super) async fn collect_consent_cookie_signals(page: &Page) -> Vec<ConsentCookieSignal> {
    let mut signals: Vec<ConsentCookieSignal> = page
        .get_cookies()
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|cookie| {
            let provider =
                crate::seo::technical::classify_tracking_cookie(&cookie.name).map(|c| c.provider);
            ConsentCookieSignal {
                category: provider
                    .as_deref()
                    .and_then(crate::seo::technical::classify_tracking_provider_category),
                provider,
                name: cookie.name,
                domain: cookie.domain,
                secure: cookie.secure,
                http_only: cookie.http_only,
                same_site: cookie
                    .same_site
                    .as_ref()
                    .map(|same_site| same_site.as_ref().to_string()),
            }
        })
        .collect();
    signals.sort();
    signals.dedup();
    signals
}

pub(super) fn build_consent_privacy_snapshot(
    before_interaction: Vec<ConsentCookieSignal>,
    after_interaction: Vec<ConsentCookieSignal>,
) -> ConsentPrivacySnapshot {
    let before_keys: BTreeSet<(String, String)> = before_interaction
        .iter()
        .map(|cookie| (cookie.name.clone(), cookie.domain.clone()))
        .collect();
    let added_after_interaction = after_interaction
        .iter()
        .filter(|cookie| !before_keys.contains(&(cookie.name.clone(), cookie.domain.clone())))
        .cloned()
        .collect();
    ConsentPrivacySnapshot {
        before_interaction,
        after_interaction,
        added_after_interaction,
    }
}

pub(super) async fn collect_navigation_snapshot(
    page: &Page,
    requested_url: &str,
) -> (
    crate::audit::NavigationSnapshot,
    crate::audit::collection::Collected<()>,
) {
    use crate::audit::capture_collectors::{navigation_collection, NavigationRaw};
    let raw = navigation_collection(
        crate::audit::collection::evaluate_js_value::<NavigationRaw>(
            page,
            "(() => { const n = performance.getEntriesByType('navigation')[0]; return { finalUrl: location.href, status: n && Number.isFinite(n.responseStatus) ? n.responseStatus : null, redirects: n ? n.redirectCount : null, readyState: document.readyState }; })()",
        )
        .await,
    );
    let state = match &raw {
        crate::audit::collection::Collected::Measured(_) => {
            crate::audit::collection::Collected::Measured(())
        }
        crate::audit::collection::Collected::Partial { gaps, .. } => {
            crate::audit::collection::Collected::Partial {
                value: (),
                gaps: gaps.clone(),
            }
        }
        crate::audit::collection::Collected::Empty(_) => {
            crate::audit::collection::Collected::Empty(())
        }
        crate::audit::collection::Collected::Failed(r) => {
            crate::audit::collection::Collected::Failed(r)
        }
        crate::audit::collection::Collected::Unsupported(r) => {
            crate::audit::collection::Collected::Unsupported(r)
        }
        crate::audit::collection::Collected::NotApplicable(r) => {
            crate::audit::collection::Collected::NotApplicable(r)
        }
    };
    let value = raw.into_value();
    let snapshot = crate::audit::NavigationSnapshot {
        requested_url: requested_url.to_string(),
        final_url: value.as_ref().map(|v| v.final_url.clone()),
        main_document_status: value
            .as_ref()
            .and_then(|v| v.status)
            .and_then(|v| u16::try_from(v).ok()),
        redirect_count: value
            .as_ref()
            .and_then(|v| v.redirects)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(0),
        ready_state: value.as_ref().map(|v| v.ready_state.clone()),
        stability: Vec::new(),
        meta_refresh: Vec::new(),
        redirect_chain: Vec::new(),
        accept_language: None,
    };
    (snapshot, state)
}
