//! Structured data (Schema.org) detection
//!
//! Detects JSON-LD, Microdata, and RDFa structured data.

use chromiumoxide::Page;
use fluent_bundle::FluentValue;
use serde::{Deserialize, Serialize};
use tracing::info;

use crate::error::Result;
use crate::seo::SeoIssue;
use crate::taxonomy::Severity;
use web_checks::structured_data::StructuralIssue;

/// Structured data analysis
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StructuredData {
    /// JSON-LD scripts found
    pub json_ld: Vec<JsonLdSchema>,
    /// Schema types detected
    pub types: Vec<SchemaType>,
    /// Has any structured data
    pub has_structured_data: bool,
    /// Detected schema types associated with rich-result features.
    /// Kept under its legacy field name for JSON compatibility.
    pub rich_snippets_potential: Vec<String>,
    /// Validation issues: missing required properties per schema block
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub schema_issues: Vec<SeoIssue>,
    /// Feature-specific required/recommended property assessment per node.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rule_assessments: Vec<crate::seo::schema_rules::SchemaRuleAssessment>,
    /// Fit between visible page intent and the detected primary schema.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit_assessment: Option<crate::seo::schema_fit::SchemaFitAssessment>,
    /// Conservative comparisons between visible content and JSON-LD values.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub content_parity: Vec<crate::seo::schema_parity::ContentParityAssessment>,
    /// Collection-only input for page-type derivation; full visible values are
    /// intentionally not duplicated in the public JSON report.
    #[serde(skip)]
    pub(crate) visible_facts: crate::seo::schema_parity::VisibleSchemaFacts,
}

/// A structured-data issue: an [`SeoIssue`] with the JSON-LD `@type` it
/// belongs to. Severity: `high` for objectively invalid vocabulary or
/// contradictory entity/geo data (#1271), `medium` for a missing required
/// property or a structural problem, `low` for a recommended property. The
/// stored message is canonical English; the PDF re-derives it with
/// [`schema_issue_text`] (#406).
pub(crate) fn schema_issue(
    schema_type: &str,
    severity: Severity,
    issue_type: String,
    message: String,
) -> SeoIssue {
    SeoIssue {
        schema_type: Some(schema_type.to_string()),
        ..SeoIssue::new(issue_type, message, severity)
    }
}

/// Localize a schema issue from its stable machine-readable key. The wording
/// is the `seo-schema-*` message of `locales/{en,de}/seo-issues.ftl`.
pub fn schema_issue_text(issue: &SeoIssue, en: bool) -> String {
    let schema_type = issue
        .schema_type
        .as_deref()
        .filter(|t| !t.is_empty())
        .unwrap_or("JSON-LD");
    let property_message = |key: &str, property: &str| {
        crate::i18n::text_args(
            key,
            &[
                ("type", FluentValue::from(schema_type.to_string())),
                ("property", FluentValue::from(property.to_string())),
            ],
            en,
        )
    };

    let plausibility = match issue.issue_type.as_str() {
        "schema_vocab_unknown_type" if has_value(issue, "suggestion") => {
            Some("seo-schema-vocab-unknown-type-suggestion")
        }
        "schema_vocab_unknown_type" => Some("seo-schema-vocab-unknown-type"),
        "schema_vocab_unknown_property" if has_value(issue, "suggestion") => {
            Some("seo-schema-vocab-unknown-property-suggestion")
        }
        "schema_vocab_unknown_property" => Some("seo-schema-vocab-unknown-property"),
        "schema_vocab_invalid_domain" => Some("seo-schema-vocab-invalid-domain"),
        "schema_vocab_invalid_range" => Some("seo-schema-vocab-invalid-range"),
        "schema_org_missing_id" => Some("seo-schema-org-missing-id"),
        "schema_geo_range_invalid" => Some("seo-schema-geo-range-invalid"),
        "schema_geo_country_mismatch" => Some("seo-schema-geo-country-mismatch"),
        "schema_geo_address_mismatch" => Some("seo-schema-geo-address-mismatch"),
        "schema_same_as_self_only" => Some("seo-schema-same-as-self-only"),
        "schema_same_as_missing_business_profile" => {
            Some("seo-schema-same-as-missing-business-profile")
        }
        "schema_same_as_missing_authority" => Some("seo-schema-same-as-missing-authority"),
        _ => None,
    };
    if let Some(key) = plausibility {
        let mut args = vec![("type", FluentValue::from(schema_type.to_string()))];
        args.extend(
            issue
                .values
                .iter()
                .map(|(name, value)| (*name, FluentValue::from(value.clone()))),
        );
        return crate::i18n::text_args(key, &args, en);
    }

    let fixed = match issue.issue_type.as_str() {
        "jsonld_parse_error" => "seo-schema-jsonld-parse-error",
        "jsonld_invalid_root" => "seo-schema-jsonld-invalid-root",
        "jsonld_missing_context" => "seo-schema-jsonld-missing-context",
        "jsonld_missing_type" => "seo-schema-jsonld-missing-type",
        "jsonld_graph_not_array" => "seo-schema-jsonld-graph-not-array",
        "jsonld_empty_document" => "seo-schema-jsonld-empty-document",
        issue_type => {
            return if let Some(prop) = issue_type.strip_prefix("schema_recommended_missing_") {
                property_message("seo-schema-recommended-missing", prop)
            } else if let Some(prop) = issue_type.strip_prefix("schema_missing_") {
                property_message("seo-schema-required-missing", prop)
            } else {
                issue.message.clone()
            };
        }
    };
    crate::i18n::text(fixed, en)
}

fn has_value(issue: &SeoIssue, name: &str) -> bool {
    issue.values.iter().any(|(n, _)| *n == name)
}

/// Short localized label for report tables: the `seo-schema-label-*` message
/// of `locales/{en,de}/seo-issues.ftl`.
pub fn schema_issue_label(issue: &SeoIssue, en: bool) -> String {
    let key = match issue.issue_type.as_str() {
        "jsonld_parse_error" => "seo-schema-label-jsonld-parse-error",
        "jsonld_invalid_root" => "seo-schema-label-jsonld-invalid-root",
        "jsonld_missing_context" => "seo-schema-label-jsonld-missing-context",
        "jsonld_missing_type" => "seo-schema-label-jsonld-missing-type",
        "jsonld_graph_not_array" => "seo-schema-label-jsonld-graph-not-array",
        "jsonld_empty_document" => "seo-schema-label-jsonld-empty-document",
        _ => "seo-schema-label-other",
    };
    crate::i18n::text(key, en)
}

/// JSON-LD schema data
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonLdSchema {
    /// Schema @type
    pub schema_type: String,
    /// All schema @type values found on the root object
    #[serde(default)]
    pub schema_types: Vec<String>,
    /// Raw JSON content
    pub content: serde_json::Value,
    /// Is valid JSON-LD
    pub is_valid: bool,
}

/// Known schema types
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SchemaType {
    Organization,
    LocalBusiness,
    Person,
    Article,
    BlogPosting,
    NewsArticle,
    Product,
    Offer,
    Event,
    Recipe,
    VideoObject,
    CollectionPage,
    ItemList,
    ProfilePage,
    JobPosting,
    SoftwareApplication,
    WebApplication,
    MobileApplication,
    WebPage,
    WebSite,
    BreadcrumbList,
    FAQPage,
    HowTo,
    Review,
    AggregateRating,
    Other(String),
}

/// The schema.org type name as written in markup (`Other("Service")` shows as
/// `Service`); report text never prints the Rust `Debug` form.
impl std::fmt::Display for SchemaType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SchemaType::Other(name) => f.write_str(name),
            known => write!(f, "{known:?}"),
        }
    }
}

impl std::str::FromStr for SchemaType {
    type Err = std::convert::Infallible;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        Ok(match s {
            "Organization" => SchemaType::Organization,
            "LocalBusiness" => SchemaType::LocalBusiness,
            "Person" => SchemaType::Person,
            "Article" => SchemaType::Article,
            "BlogPosting" => SchemaType::BlogPosting,
            "NewsArticle" => SchemaType::NewsArticle,
            "Product" => SchemaType::Product,
            "Offer" => SchemaType::Offer,
            "Event" => SchemaType::Event,
            "Recipe" => SchemaType::Recipe,
            "VideoObject" => SchemaType::VideoObject,
            "CollectionPage" => SchemaType::CollectionPage,
            "ItemList" => SchemaType::ItemList,
            "ProfilePage" => SchemaType::ProfilePage,
            "JobPosting" => SchemaType::JobPosting,
            "SoftwareApplication" => SchemaType::SoftwareApplication,
            "WebApplication" => SchemaType::WebApplication,
            "MobileApplication" => SchemaType::MobileApplication,
            "WebPage" => SchemaType::WebPage,
            "WebSite" => SchemaType::WebSite,
            "BreadcrumbList" => SchemaType::BreadcrumbList,
            "FAQPage" => SchemaType::FAQPage,
            "HowTo" => SchemaType::HowTo,
            "Review" => SchemaType::Review,
            "AggregateRating" => SchemaType::AggregateRating,
            other => SchemaType::Other(other.to_string()),
        })
    }
}

impl SchemaType {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Organization => "Organization",
            Self::LocalBusiness => "LocalBusiness",
            Self::Person => "Person",
            Self::Article => "Article",
            Self::BlogPosting => "BlogPosting",
            Self::NewsArticle => "NewsArticle",
            Self::Product => "Product",
            Self::Offer => "Offer",
            Self::Event => "Event",
            Self::Recipe => "Recipe",
            Self::VideoObject => "VideoObject",
            Self::CollectionPage => "CollectionPage",
            Self::ItemList => "ItemList",
            Self::ProfilePage => "ProfilePage",
            Self::JobPosting => "JobPosting",
            Self::SoftwareApplication => "SoftwareApplication",
            Self::WebApplication => "WebApplication",
            Self::MobileApplication => "MobileApplication",
            Self::WebPage => "WebPage",
            Self::WebSite => "WebSite",
            Self::BreadcrumbList => "BreadcrumbList",
            Self::FAQPage => "FAQPage",
            Self::HowTo => "HowTo",
            Self::Review => "Review",
            Self::AggregateRating => "AggregateRating",
            Self::Other(s) => s,
        }
    }

    pub fn is_local_business_like(&self) -> bool {
        let name = self.as_str();
        matches!(self, Self::LocalBusiness)
            || web_checks::structured_data::is_subtype_of(name, "LocalBusiness")
            || name.ends_with("Business")
            || name.ends_with("Store")
            || name.ends_with("Restaurant")
    }

    pub fn is_organization_like(&self) -> bool {
        let name = self.as_str();
        self.is_local_business_like()
            || matches!(self, Self::Organization)
            || web_checks::structured_data::is_subtype_of(name, "Organization")
    }

    /// The schema type behind a possible search feature — the bare type name,
    /// never a promise about the result it might produce. Detecting `FAQPage`
    /// says the markup is present, not that Google renders an FAQ rich result
    /// for it, so the label no longer carries "Rich Snippet". Language-neutral;
    /// stored in the JSON report verbatim.
    pub fn rich_snippet_type(&self) -> Option<&'static str> {
        match self {
            SchemaType::Article | SchemaType::BlogPosting | SchemaType::NewsArticle => {
                Some("Article")
            }
            SchemaType::Product => Some("Product"),
            SchemaType::Recipe => Some("Recipe"),
            SchemaType::Event => Some("Event"),
            SchemaType::FAQPage => Some("FAQPage"),
            // Google removed HowTo rich results; keep the schema in the
            // inventory without presenting it as a current search feature.
            SchemaType::HowTo => None,
            SchemaType::Review | SchemaType::AggregateRating => Some("Review"),
            SchemaType::BreadcrumbList => Some("BreadcrumbList"),
            SchemaType::VideoObject => Some("VideoObject"),
            SchemaType::ProfilePage => Some("ProfilePage"),
            SchemaType::JobPosting => Some("JobPosting"),
            SchemaType::SoftwareApplication
            | SchemaType::WebApplication
            | SchemaType::MobileApplication => Some("SoftwareApplication"),
            SchemaType::LocalBusiness => Some("LocalBusiness"),
            _ => None,
        }
    }
}

/// Structured data script (JSON-LD, microdata, RDFa).
pub(crate) static STRUCTURED_DATA: crate::contracts::collection::CollectorSpec =
    crate::contracts::collection::CollectorSpec {
        id: "seo.structured_data",
        module: "seo",
        method: crate::contracts::collection::CollectionMethod::JavaScript,
        method_version: 1,
        scoring: false,
    };

/// Detect structured data on a page
pub async fn detect_structured_data(
    page: &Page,
    log: &crate::contracts::collection::CollectionLog,
) -> Result<StructuredData> {
    info!("Detecting structured data...");

    let js_code = include_str!("js/structured_data.js");

    let parsed = serde_json::Value::Object(
        log.record(
            &STRUCTURED_DATA,
            crate::contracts::collection::evaluate_js::<crate::contracts::collection::JsObject>(
                page, js_code,
            )
            .await,
        )
        .into_result(&STRUCTURED_DATA)?,
    );
    let scripts: Vec<String> = parsed["jsonLd"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let mut structured_data = analyze_structured_data_payloads(
        &scripts,
        parsed["microdata"].as_bool().unwrap_or(false),
        parsed["rdfa"].as_bool().unwrap_or(false),
    );
    if let Some(facts) = log
        .record(
            &crate::seo::schema_parity::VISIBLE_FACTS,
            crate::seo::schema_parity::extract_visible_schema_facts(page).await,
        )
        .into_value()
    {
        structured_data.visible_facts = facts;
        structured_data.content_parity = crate::seo::schema_parity::assess_content_parity(
            &structured_data.json_ld,
            &structured_data.visible_facts,
        );
    }

    info!(
        "Structured data: {} JSON-LD schemas, {} types, {} rich snippet opportunities",
        structured_data
            .json_ld
            .iter()
            .filter(|schema| schema.is_valid && !schema.schema_types.is_empty())
            .count(),
        structured_data.types.len(),
        structured_data.rich_snippets_potential.len()
    );

    Ok(structured_data)
}

pub(crate) fn analyze_structured_data_payloads(
    scripts: &[String],
    has_microdata: bool,
    has_rdfa: bool,
) -> StructuredData {
    let mut json_ld = Vec::new();
    let mut schema_issues = Vec::new();

    for (block_index, (raw, block)) in scripts
        .iter()
        .zip(web_checks::structured_data::parse_blocks(scripts))
        .enumerate()
    {
        if block.json_error.is_some() || block.issues.contains(&StructuralIssue::EmptyScript) {
            json_ld.push(JsonLdSchema {
                schema_type: String::new(),
                schema_types: Vec::new(),
                content: serde_json::json!({
                    "raw": raw.chars().take(200).collect::<String>()
                }),
                is_valid: false,
            });
        }
        for issue in &block.issues {
            schema_issues.push(structural_issue(*issue, block_index, &block));
        }
        json_ld.extend(block.nodes.into_iter().map(|node| JsonLdSchema {
            schema_type: node.types.first().cloned().unwrap_or_default(),
            schema_types: node.types,
            content: node.content,
            is_valid: true,
        }));
    }

    let mut types = Vec::new();
    let mut rich_snippets_potential = Vec::new();
    for schema in json_ld.iter().filter(|schema| schema.is_valid) {
        for type_str in &schema.schema_types {
            let schema_type: SchemaType = type_str
                .parse()
                .unwrap_or(SchemaType::Other(type_str.to_string()));
            if let Some(rich_snippet) = schema_type.rich_snippet_type() {
                if !rich_snippets_potential
                    .iter()
                    .any(|item| item == rich_snippet)
                {
                    rich_snippets_potential.push(rich_snippet.to_string());
                }
            }
            if !types.contains(&schema_type) {
                types.push(schema_type);
            }
        }
    }

    let rule_assessments = build_rule_assessments(
        &json_ld,
        crate::seo::schema_rules::ProductRuleContext::Indeterminate,
    );
    schema_issues.extend(rule_assessments.iter().flat_map(rule_assessment_issues));
    schema_issues.extend(crate::seo::schema_plausibility::collect_plausibility_issues(&json_ld));

    StructuredData {
        json_ld,
        types,
        has_structured_data: !scripts.is_empty() || has_microdata || has_rdfa,
        rich_snippets_potential,
        schema_issues,
        rule_assessments,
        fit_assessment: None,
        content_parity: Vec::new(),
        visible_facts: crate::seo::schema_parity::VisibleSchemaFacts::default(),
    }
}

pub(crate) fn refresh_rule_assessments(
    structured_data: &mut StructuredData,
    product_context: crate::seo::schema_rules::ProductRuleContext,
) {
    structured_data
        .schema_issues
        .retain(|issue| !issue.issue_type.starts_with("schema_rule_"));
    structured_data.rule_assessments =
        build_rule_assessments(&structured_data.json_ld, product_context);
    structured_data.schema_issues.extend(
        structured_data
            .rule_assessments
            .iter()
            .flat_map(rule_assessment_issues),
    );
}

fn build_rule_assessments(
    schemas: &[JsonLdSchema],
    product_context: crate::seo::schema_rules::ProductRuleContext,
) -> Vec<crate::seo::schema_rules::SchemaRuleAssessment> {
    // A `{"@id": …}` reference to another node of the page reads as that node.
    let page = web_checks::structured_data::Block {
        nodes: schemas
            .iter()
            .map(|schema| web_checks::structured_data::Node {
                types: schema.schema_types.clone(),
                content: schema.content.clone(),
            })
            .collect(),
        issues: Vec::new(),
        json_error: None,
    };
    let resolved = web_checks::structured_data::resolve_references(std::slice::from_ref(&page));
    schemas
        .iter()
        .enumerate()
        .filter(|(_, schema)| schema.is_valid)
        .flat_map(|(node_index, schema)| {
            let content = &resolved[0][node_index];
            schema.schema_types.iter().flat_map(move |schema_type| {
                crate::seo::schema_rules::assess_node(
                    node_index,
                    schema_type,
                    content,
                    product_context,
                )
            })
        })
        .collect()
}

fn rule_assessment_issues(
    assessment: &crate::seo::schema_rules::SchemaRuleAssessment,
) -> Vec<SeoIssue> {
    if assessment.requirement_status
        != crate::seo::schema_rules::SchemaRequirementStatus::MissingRequiredProperties
    {
        return Vec::new();
    }

    assessment
        .missing_required
        .iter()
        .map(|property| {
            schema_issue(
                &assessment.schema_type,
                Severity::Medium,
                format!(
                    "schema_rule_missing_{}_{}",
                    assessment.feature.key(),
                    property
                        .chars()
                        .map(|character| {
                            if character.is_ascii_alphanumeric() {
                                character
                            } else {
                                '_'
                            }
                        })
                        .collect::<String>()
                        .trim_matches('_')
                ),
                format!(
                    "{}: required property condition \"{}\" is not met for {}",
                    assessment.schema_type,
                    property,
                    crate::seo::schema_rules::feature_label(assessment.feature, true)
                ),
            )
        })
        .collect()
}

/// A structural problem from `web_checks::structured_data` as a stored
/// schema issue: stable key for the report, canonical English message (#406).
fn structural_issue(
    issue: StructuralIssue,
    block_index: usize,
    block: &web_checks::structured_data::Block,
) -> SeoIssue {
    let block_no = block_index + 1;
    let (issue_type, message) = match issue {
        StructuralIssue::InvalidJson | StructuralIssue::EmptyScript => (
            "jsonld_parse_error",
            format!(
                "JSON-LD block {block_no} contains invalid JSON: {}",
                block
                    .json_error
                    .as_deref()
                    .unwrap_or("EOF while parsing a value at line 1 column 0")
            ),
        ),
        StructuralIssue::InvalidRoot => (
            "jsonld_invalid_root",
            format!("JSON-LD block {block_no} has a root or array entry that is not an object"),
        ),
        StructuralIssue::EmptyDocument => (
            "jsonld_empty_document",
            format!("JSON-LD block {block_no} contains no nodes"),
        ),
        StructuralIssue::GraphNotArray => (
            "jsonld_graph_not_array",
            "JSON-LD @graph value is not an array".to_string(),
        ),
        // Not schema.org, no context at all, or a @graph container without
        // one: the report treats all three as a missing schema.org context.
        StructuralIssue::MissingContext
        | StructuralIssue::NonSchemaOrgContext
        | StructuralIssue::GraphWithoutContext => (
            "jsonld_missing_context",
            "No schema.org @context found for JSON-LD node".to_string(),
        ),
        StructuralIssue::MissingType => (
            "jsonld_missing_type",
            "JSON-LD node has no @type".to_string(),
        ),
    };
    schema_issue("JSON-LD", Severity::Medium, issue_type.to_string(), message)
}

/// Counter-cases of [`STRUCTURED_DATA`] (#777).
#[cfg(test)]
pub(crate) fn counter_cases() {
    crate::contracts::collection::assert_js_contract::<crate::contracts::collection::JsObject>(
        serde_json::json!({"jsonLd": []}),
    );
    // A failed collection stops the module instead of yielding a default.
    assert!(
        crate::contracts::collection::Collected::<crate::contracts::collection::JsObject>::Failed(
            "x"
        )
        .into_result(&STRUCTURED_DATA)
        .is_err()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn astro_structured_data_exports_work_inline_and_as_graph_without_runtime_dependency() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/astro_structured_data_components.json"
        ))
        .unwrap();
        let components = fixture["components"].as_array().unwrap();
        let inline = fixture["inline"].as_array().unwrap();
        assert_eq!(components.len(), 18);
        assert_eq!(inline.len(), 17); // SchemaGraph is the graph container.

        for item in inline {
            let payload = item["payload"].to_string();
            let data = analyze_structured_data_payloads(&[payload], false, false);
            assert!(
                !data.json_ld.is_empty(),
                "{} inline fixture",
                item["component"]
            );
            assert!(!data
                .schema_issues
                .iter()
                .any(|issue| issue.issue_type.starts_with("jsonld_")));
        }

        let graph = fixture["useGraph"].to_string();
        let data = analyze_structured_data_payloads(&[graph], false, false);
        assert_eq!(data.json_ld.len(), inline.len());
        assert!(!data
            .schema_issues
            .iter()
            .any(|issue| issue.issue_type.starts_with("jsonld_")));
    }

    #[test]
    fn a_reference_to_a_node_of_the_page_reads_as_that_node() {
        let graph = |main_entity: &str| {
            format!(
                r##"{{"@context":"https://schema.org","@graph":[{{"@type":"ProfilePage","name":"Ada","mainEntity":{main_entity}}},{{"@type":"Person","@id":"https://example.com/#person","name":"Ada"}}]}}"##
            )
        };
        let missing = |main_entity: &str| -> Vec<String> {
            analyze_structured_data_payloads(&[graph(main_entity)], false, false)
                .rule_assessments
                .iter()
                .filter(|a| a.schema_type == "ProfilePage")
                .flat_map(|a| a.missing_required.clone())
                .collect()
        };
        assert!(missing(r##"{"@id":"https://example.com/#person"}"##).is_empty());
        assert!(missing(r##"{"@id":"https://example.com/#nobody"}"##)
            .contains(&"mainEntity.name".to_string()));
    }

    #[test]
    fn test_schema_type_from_str() {
        assert_eq!(
            "Article".parse::<SchemaType>().unwrap(),
            SchemaType::Article
        );
        assert_eq!(
            "Product".parse::<SchemaType>().unwrap(),
            SchemaType::Product
        );
        assert!(matches!(
            "CustomType".parse::<SchemaType>().unwrap(),
            SchemaType::Other(_)
        ));
    }

    #[test]
    fn test_rich_snippet_type() {
        assert_eq!(SchemaType::Article.rich_snippet_type(), Some("Article"));
        assert_eq!(SchemaType::Product.rich_snippet_type(), Some("Product"));
        assert_eq!(SchemaType::Organization.rich_snippet_type(), None);
        assert_eq!(SchemaType::HowTo.rich_snippet_type(), None);
    }

    #[test]
    fn organization_like_accepts_schema_subtypes() {
        assert!(SchemaType::Organization.is_organization_like());
        assert!(SchemaType::LocalBusiness.is_organization_like());
        assert!(SchemaType::Other("LegalService".into()).is_organization_like());
        assert!(SchemaType::Other("MedicalOrganization".into()).is_organization_like());
        assert!(!SchemaType::Person.is_organization_like());
        assert!(!SchemaType::WebSite.is_organization_like());
    }

    #[test]
    fn product_schema_accepts_review_instead_of_offer() {
        let data = analyze_structured_data_payloads(
            &[serde_json::json!({
                "@context": "https://schema.org",
                "@type": "Product",
                "name": "Audit",
                "review": {"@type": "Review", "author": {"@type": "Person", "name": "Ada"}}
            })
            .to_string()],
            false,
            false,
        );

        assert!(!data.schema_issues.iter().any(|issue| issue
            .issue_type
            .starts_with("schema_rule_missing_product_snippet")));
    }

    #[test]
    fn article_schema_reports_recommended_properties_separately() {
        let data = analyze_structured_data_payloads(
            &[serde_json::json!({
                "@context": "https://schema.org",
                "@type": "Article",
                "headline": "Accessibility audit",
                "image": "https://example.com/article.png",
                "author": { "@type": "Person", "name": "Ada" },
                "datePublished": "2026-01-01"
            })
            .to_string()],
            false,
            false,
        );

        assert!(!data
            .schema_issues
            .iter()
            .any(|issue| issue.severity == Severity::Medium));
        assert!(data.rule_assessments[0]
            .missing_recommended
            .contains(&"dateModified".to_string()));
    }

    #[test]
    fn empty_schema_properties_count_as_missing() {
        let data = analyze_structured_data_payloads(
            &[serde_json::json!({
                "@context": "https://schema.org",
                "@type": "BreadcrumbList",
                "itemListElement": []
            })
            .to_string()],
            false,
            false,
        );

        assert!(data.schema_issues.iter().any(|issue| {
            issue.severity == Severity::Medium
                && issue
                    .issue_type
                    .starts_with("schema_rule_missing_breadcrumb_itemListElement")
        }));
    }

    #[test]
    fn graph_nodes_are_normalized_once_without_container_false_positives() {
        let data = analyze_structured_data_payloads(
            &[serde_json::json!({
                "@context": "https://schema.org",
                "@graph": [
                    {
                        "@type": "Product",
                        "name": "Gadget",
                        "image": "https://example.com/gadget.jpg",
                        "offers": {"@type": "Offer", "price": "29.99", "priceCurrency": "EUR"}
                    },
                    {
                        "@type": "BreadcrumbList",
                        "itemListElement": [
                            {"@type": "ListItem", "position": 1, "name": "Home", "item": "https://example.com"},
                            {"@type": "ListItem", "position": 2, "name": "Products"}
                        ]
                    }
                ]
            })
            .to_string()],
            false,
            false,
        );

        assert_eq!(data.json_ld.len(), 2);
        assert_eq!(data.json_ld[0].schema_type, "Product");
        assert_eq!(data.json_ld[1].schema_type, "BreadcrumbList");
        assert!(!data
            .schema_issues
            .iter()
            .any(|issue| issue.severity == Severity::Medium));
    }

    #[test]
    fn top_level_array_is_expanded_into_individual_nodes() {
        let data = analyze_structured_data_payloads(
            &[serde_json::json!([
                {
                    "@context": "https://schema.org",
                    "@type": "WebSite",
                    "name": "Example",
                    "url": "https://example.com"
                },
                {
                    "@context": "https://schema.org",
                    "@type": "WebPage",
                    "name": "About",
                    "url": "https://example.com/about"
                }
            ])
            .to_string()],
            false,
            false,
        );

        assert_eq!(data.json_ld.len(), 2);
        assert_eq!(data.types, vec![SchemaType::WebSite, SchemaType::WebPage]);
    }

    #[test]
    fn invalid_json_is_preserved_as_a_visible_structural_issue() {
        let data = analyze_structured_data_payloads(
            &[r#"{"@context":"https://schema.org","@type":"Product""#.to_string()],
            false,
            false,
        );

        assert!(data.has_structured_data);
        assert_eq!(data.json_ld.len(), 1);
        assert!(!data.json_ld[0].is_valid);
        assert!(data
            .schema_issues
            .iter()
            .any(|issue| issue.issue_type == "jsonld_parse_error"));
        assert!(data.schema_issues[0].message.starts_with("JSON-LD block 1"));
    }

    #[test]
    fn stored_schema_issue_messages_remain_canonical_english() {
        let data = analyze_structured_data_payloads(
            &[
                serde_json::json!({
                    "@context": "https://schema.org",
                    "@type": "Product",
                    "name": "Incomplete product"
                })
                .to_string(),
                r#"{"@type":"Product""#.to_string(),
            ],
            false,
            false,
        );

        assert!(data
            .schema_issues
            .iter()
            .all(|issue| !issue.message.contains("Pflichtfeld")
                && !issue.message.contains("Empfohlenes Feld")
                && !issue.message.contains("ungültig")));
    }

    #[test]
    fn full_schema_type_iri_is_normalized_to_known_type() {
        let data = analyze_structured_data_payloads(
            &[serde_json::json!({
                "@context": "https://schema.org",
                "@type": "https://schema.org/Product",
                "name": "Gadget",
                "image": "https://example.com/gadget.jpg",
                "offers": {"@type": "Offer", "price": "29.99", "priceCurrency": "EUR"}
            })
            .to_string()],
            false,
            false,
        );

        assert_eq!(data.json_ld[0].schema_type, "Product");
        assert_eq!(data.types, vec![SchemaType::Product]);
    }

    #[test]
    fn missing_context_and_type_are_reported_separately() {
        let data = analyze_structured_data_payloads(
            &[serde_json::json!({"name": "Untyped node"}).to_string()],
            false,
            false,
        );

        let issue_types: Vec<_> = data
            .schema_issues
            .iter()
            .map(|issue| issue.issue_type.as_str())
            .collect();
        assert!(issue_types.contains(&"jsonld_missing_context"));
        assert!(issue_types.contains(&"jsonld_missing_type"));
    }

    #[test]
    fn display_never_prints_the_debug_form() {
        assert_eq!(SchemaType::Other("Service".into()).to_string(), "Service");
        assert_eq!(SchemaType::FAQPage.to_string(), "FAQPage");
        assert!(!SchemaType::Other("Dentist".into())
            .to_string()
            .contains("Other("));
    }
}
