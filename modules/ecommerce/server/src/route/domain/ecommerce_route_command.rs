//! Pure classification for the exact-path `POST /ecommerce` dispatch.
//!
//! Mirrors the retained TypeScript route plus its native listing bridge:
//! `entity:"listing"` is the native fence (create / retitle / review),
//! a string `id` is a retained `changeEcommerce` command (channel review,
//! cart abandon, checkout action), and a non-string `id` creates by
//! `entity` (channel, cart, cart line, checkout). Bodies are stripped to
//! the exact sub-path wire shapes so the owning sub-path parsers revalidate
//! them unchanged. Checkout creation/action carry only the TypeScript
//! schema facts: the sales-order id and fulfillment/return derivations are
//! composition ports behind the route-command backend. No transport,
//! session or SQL lives here.
use crate::cart::domain::cart::valid_date;
use crate::shared::domain::command::{js_trim, request_invalid};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};

/// One classified exact-path Ecommerce command. Bodies are already
/// stripped to their sub-path shapes; checkout creation carries typed
/// schema facts instead of a body because the sales order is derived by
/// composition.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EcommerceRouteCommand<'a> {
    ListingCreate {
        body: Value,
    },
    ListingChange {
        listing_id: &'a str,
        body: Value,
    },
    ListingReview {
        body: Value,
    },
    ChannelCreate {
        body: Value,
    },
    ChannelReview {
        body: Value,
    },
    CartCreate {
        body: Value,
    },
    CartLine {
        cart_id: &'a str,
        body: Value,
    },
    CartAbandon {
        cart_id: &'a str,
        body: Value,
    },
    CheckoutCreate {
        cart_id: &'a str,
        expected_version: i64,
        order_date: &'a str,
        due_date: &'a str,
    },
    CheckoutAction {
        checkout_id: &'a str,
        body: Value,
    },
}

const LISTING_REVIEW_ACTIONS: [&str; 4] = ["publish", "reject", "retire", "activate"];
const CHANNEL_REVIEW_ACTIONS: [&str; 3] = ["activate", "reject", "retire"];
const CHECKOUT_ACTIONS: [&str; 3] = ["approve-order", "sync-fulfillment", "request-return"];

fn bridge_invalid() -> BusinessError {
    BusinessError::invalid(
        "NATIVE_ECOMMERCE_LISTING_REQUEST_INVALID",
        "The native Ecommerce listing command could not be completed.",
    )
}

fn entity_required(message: &'static str) -> BusinessError {
    BusinessError::invalid("ECOMMERCE_ENTITY_REQUIRED", message)
}

fn transition_invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("INVALID_ECOMMERCE_TRANSITION", message)
}

fn identifier(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
}

fn identifier_field<'a>(input: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    input
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| identifier(value))
}

fn positive(input: &Map<String, Value>, key: &str) -> Option<i64> {
    input
        .get(key)
        .and_then(Value::as_i64)
        .filter(|value| *value >= 1)
}

fn required_text<'a>(input: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    input
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| value.chars().count() <= 2000 && !js_trim(value).is_empty())
}

fn copy_keys(input: &Map<String, Value>, keys: &[&str]) -> Value {
    let mut body = Map::new();
    for key in keys {
        if let Some(value) = input.get(*key) {
            body.insert((*key).to_owned(), value.clone());
        }
    }
    Value::Object(body)
}

fn listing_command<'a>(
    input: &'a Map<String, Value>,
) -> Result<EcommerceRouteCommand<'a>, BusinessError> {
    if let Some(id) = input.get("id").and_then(Value::as_str) {
        if !identifier(id) {
            return Err(bridge_invalid());
        }
        if let Some(action) = input.get("action").and_then(Value::as_str) {
            if !LISTING_REVIEW_ACTIONS.contains(&action) {
                return Err(bridge_invalid());
            }
            let expected_version = positive(input, "expectedVersion").ok_or_else(bridge_invalid)?;
            let reason = required_text(input, "reason").ok_or_else(bridge_invalid)?;
            let mut body = Map::new();
            body.insert("kind".into(), Value::String("listing".into()));
            body.insert("id".into(), Value::String(id.to_owned()));
            body.insert("action".into(), Value::String(action.to_owned()));
            body.insert("expectedVersion".into(), Value::from(expected_version));
            body.insert("reason".into(), Value::String(reason.to_owned()));
            return Ok(EcommerceRouteCommand::ListingReview {
                body: Value::Object(body),
            });
        }
        let expected_version = positive(input, "expectedVersion").ok_or_else(bridge_invalid)?;
        let title = required_text(input, "title").ok_or_else(bridge_invalid)?;
        let mut body = Map::new();
        body.insert("expectedVersion".into(), Value::from(expected_version));
        body.insert("title".into(), Value::String(title.to_owned()));
        return Ok(EcommerceRouteCommand::ListingChange {
            listing_id: id,
            body: Value::Object(body),
        });
    }
    let channel_id = identifier_field(input, "channelId").ok_or_else(bridge_invalid)?;
    let product_id = identifier_field(input, "productId").ok_or_else(bridge_invalid)?;
    let title = input
        .get("title")
        .and_then(Value::as_str)
        .filter(|value| value.chars().count() <= 200 && !js_trim(value).is_empty())
        .ok_or_else(bridge_invalid)?;
    let currency = input
        .get("currency")
        .and_then(Value::as_str)
        .filter(|value| {
            value.chars().count() == 3 && value.bytes().all(|byte| byte.is_ascii_alphabetic())
        })
        .ok_or_else(bridge_invalid)?;
    let price = input
        .get("price")
        .and_then(Value::as_str)
        .filter(|value| value.chars().count() <= 40 && !js_trim(value).is_empty())
        .ok_or_else(bridge_invalid)?;
    let mut body = Map::new();
    body.insert("channelId".into(), Value::String(channel_id.to_owned()));
    body.insert("productId".into(), Value::String(product_id.to_owned()));
    body.insert("title".into(), Value::String(title.to_owned()));
    body.insert("currency".into(), Value::String(currency.to_owned()));
    body.insert("price".into(), Value::String(price.to_owned()));
    Ok(EcommerceRouteCommand::ListingCreate {
        body: Value::Object(body),
    })
}

/// Classify one decoded exact-path body. The retained route reads
/// `input.id`/`input.entity` directly, so a non-object has neither and
/// fails with the route's entity-required error.
pub fn ecommerce_route_command(input: &Value) -> Result<EcommerceRouteCommand<'_>, BusinessError> {
    let Some(input) = input.as_object() else {
        return Err(entity_required("Choose an E-commerce command."));
    };
    let entity = input.get("entity").and_then(Value::as_str);
    if entity == Some("listing") {
        return listing_command(input);
    }
    if let Some(id) = input.get("id").and_then(Value::as_str) {
        let action = input.get("action").and_then(Value::as_str);
        return match entity {
            Some("cart") => match action {
                Some("abandon") => Ok(EcommerceRouteCommand::CartAbandon {
                    cart_id: id,
                    body: copy_keys(input, &["expectedVersion", "reason"]),
                }),
                Some(_) => Err(transition_invalid(
                    "Use the retained cart abandonment command.",
                )),
                None => Err(request_invalid()),
            },
            Some("channel") => match action {
                Some(action) if CHANNEL_REVIEW_ACTIONS.contains(&action) => {
                    let mut body = copy_keys(input, &["action", "expectedVersion", "reason"]);
                    if let Value::Object(map) = &mut body {
                        map.insert("kind".into(), Value::String("channel".into()));
                        map.insert("id".into(), Value::String(id.to_owned()));
                    }
                    Ok(EcommerceRouteCommand::ChannelReview { body })
                }
                Some(_) => Err(transition_invalid(
                    "Use the lifecycle command belonging to this record.",
                )),
                None => Err(request_invalid()),
            },
            Some("checkout") => match action {
                Some(action) if CHECKOUT_ACTIONS.contains(&action) => {
                    Ok(EcommerceRouteCommand::CheckoutAction {
                        checkout_id: id,
                        body: copy_keys(
                            input,
                            &[
                                "action",
                                "expectedVersion",
                                "reason",
                                "expiresAt",
                                "fulfillmentId",
                                "fulfillmentVersion",
                                "date",
                                "lines",
                            ],
                        ),
                    })
                }
                Some(_) => Err(BusinessError::new(
                    FailureKind::Conflict,
                    "INVALID_ECOMMERCE_TRANSITION",
                    "Unsupported checkout action.",
                )),
                None => Err(request_invalid()),
            },
            _ => Err(entity_required("Choose an original Ecommerce command.")),
        };
    }
    match entity {
        Some("channel") => Ok(EcommerceRouteCommand::ChannelCreate {
            body: copy_keys(input, &["name", "channelType", "configuration"]),
        }),
        Some("cart") => Ok(EcommerceRouteCommand::CartCreate {
            body: copy_keys(input, &["channelId", "partyId", "warehouseId", "currency"]),
        }),
        Some("cart-line") => {
            let cart_id = identifier_field(input, "cartId").ok_or_else(request_invalid)?;
            Ok(EcommerceRouteCommand::CartLine {
                cart_id,
                body: copy_keys(
                    input,
                    &["expectedVersion", "listingId", "listingVersion", "quantity"],
                ),
            })
        }
        Some("checkout") => {
            let cart_id = identifier_field(input, "cartId").ok_or_else(request_invalid)?;
            let expected_version =
                positive(input, "expectedVersion").ok_or_else(request_invalid)?;
            let order_date = input
                .get("orderDate")
                .and_then(Value::as_str)
                .filter(|value| valid_date(value))
                .ok_or_else(request_invalid)?;
            let due_date = input
                .get("dueDate")
                .and_then(Value::as_str)
                .filter(|value| valid_date(value))
                .ok_or_else(request_invalid)?;
            Ok(EcommerceRouteCommand::CheckoutCreate {
                cart_id,
                expected_version,
                order_date,
                due_date,
            })
        }
        _ => Err(entity_required("Choose an E-commerce command.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn listing_fence_strips_to_bridge_bodies() {
        let create = json!({
            "entity":"listing","channelId":"channel-1","productId":"product-1",
            "title":"Valid title","currency":"usd","price":"12.50","extra":true
        });
        assert_eq!(
            ecommerce_route_command(&create),
            Ok(EcommerceRouteCommand::ListingCreate {
                body: json!({
                    "channelId":"channel-1","productId":"product-1",
                    "title":"Valid title","currency":"usd","price":"12.50"
                }),
            })
        );
        let change = json!({
            "entity":"listing","id":"listing-1","expectedVersion":1,"title":"New title"
        });
        assert_eq!(
            ecommerce_route_command(&change),
            Ok(EcommerceRouteCommand::ListingChange {
                listing_id: "listing-1",
                body: json!({"expectedVersion":1,"title":"New title"}),
            })
        );
        let review = json!({
            "entity":"listing","id":"listing-1","action":"publish",
            "expectedVersion":1,"reason":"Ready to sell","title":"dropped"
        });
        assert_eq!(
            ecommerce_route_command(&review),
            Ok(EcommerceRouteCommand::ListingReview {
                body: json!({
                    "kind":"listing","id":"listing-1","action":"publish",
                    "expectedVersion":1,"reason":"Ready to sell"
                }),
            })
        );
    }

    #[test]
    fn listing_fence_rejects_non_bridge_shapes() {
        for input in [
            json!({"entity":"listing","id":"listing-1","action":"archive","expectedVersion":1,"reason":"x"}),
            json!({"entity":"listing","id":"","expectedVersion":1,"title":"New"}),
            json!({"entity":"listing","channelId":"channel-1","productId":"product-1","title":"T","currency":"US","price":"1.00"}),
            json!({"entity":"listing","id":"listing-1","expectedVersion":0,"title":"New"}),
        ] {
            assert_eq!(
                ecommerce_route_command(&input).unwrap_err().code,
                "NATIVE_ECOMMERCE_LISTING_REQUEST_INVALID",
                "{input}"
            );
        }
    }

    #[test]
    fn retained_string_id_branches_strip_to_subpath_shapes() {
        let review = json!({
            "entity":"channel","id":"channel-1","action":"activate",
            "expectedVersion":1,"reason":"Approved channel","extra":true
        });
        assert_eq!(
            ecommerce_route_command(&review),
            Ok(EcommerceRouteCommand::ChannelReview {
                body: json!({
                    "kind":"channel","id":"channel-1","action":"activate",
                    "expectedVersion":1,"reason":"Approved channel"
                }),
            })
        );
        let abandon = json!({
            "entity":"cart","id":"cart-1","action":"abandon",
            "expectedVersion":2,"reason":"Customer cancelled"
        });
        assert_eq!(
            ecommerce_route_command(&abandon),
            Ok(EcommerceRouteCommand::CartAbandon {
                cart_id: "cart-1",
                body: json!({"expectedVersion":2,"reason":"Customer cancelled"}),
            })
        );
        let action = json!({
            "entity":"checkout","id":"checkout-1","action":"approve-order",
            "expectedVersion":1,"reason":"Order approved","expiresAt":999,
            "salesOrderVersion":7
        });
        assert_eq!(
            ecommerce_route_command(&action),
            Ok(EcommerceRouteCommand::CheckoutAction {
                checkout_id: "checkout-1",
                body: json!({
                    "action":"approve-order","expectedVersion":1,
                    "reason":"Order approved","expiresAt":999
                }),
            })
        );
    }

    #[test]
    fn retained_string_id_rejects_wrong_transitions() {
        let cart = json!({
            "entity":"cart","id":"cart-1","action":"activate",
            "expectedVersion":1,"reason":"Wrong command"
        });
        assert_eq!(
            ecommerce_route_command(&cart).unwrap_err().code,
            "INVALID_ECOMMERCE_TRANSITION"
        );
        let channel = json!({
            "entity":"channel","id":"channel-1","action":"publish",
            "expectedVersion":1,"reason":"Wrong command"
        });
        assert_eq!(
            ecommerce_route_command(&channel).unwrap_err().code,
            "INVALID_ECOMMERCE_TRANSITION"
        );
        let checkout = json!({
            "entity":"checkout","id":"checkout-1","action":"abandon",
            "expectedVersion":1,"reason":"Wrong command"
        });
        let error = ecommerce_route_command(&checkout).unwrap_err();
        assert_eq!(error.code, "INVALID_ECOMMERCE_TRANSITION");
        assert_eq!(error.kind, FailureKind::Conflict);
        let unknown = json!({
            "entity":"mystery","id":"record-1","action":"activate",
            "expectedVersion":1,"reason":"Wrong entity"
        });
        assert_eq!(
            ecommerce_route_command(&unknown).unwrap_err().code,
            "ECOMMERCE_ENTITY_REQUIRED"
        );
    }

    #[test]
    fn retained_creates_strip_entity_and_validate_checkout_facts() {
        let channel = json!({
            "entity":"channel","id":7,"name":"Web shop",
            "channelType":"web","configuration":{},"extra":true
        });
        assert_eq!(
            ecommerce_route_command(&channel),
            Ok(EcommerceRouteCommand::ChannelCreate {
                body: json!({
                    "name":"Web shop","channelType":"web","configuration":{}
                }),
            })
        );
        let line = json!({
            "entity":"cart-line","cartId":"cart-1","expectedVersion":1,
            "listingId":"listing-1","listingVersion":1,"quantity":"2"
        });
        assert_eq!(
            ecommerce_route_command(&line),
            Ok(EcommerceRouteCommand::CartLine {
                cart_id: "cart-1",
                body: json!({
                    "expectedVersion":1,"listingId":"listing-1",
                    "listingVersion":1,"quantity":"2"
                }),
            })
        );
        let checkout = json!({
            "entity":"checkout","cartId":"cart-1","expectedVersion":1,
            "orderDate":"2026-03-01","dueDate":"2026-03-05"
        });
        assert_eq!(
            ecommerce_route_command(&checkout),
            Ok(EcommerceRouteCommand::CheckoutCreate {
                cart_id: "cart-1",
                expected_version: 1,
                order_date: "2026-03-01",
                due_date: "2026-03-05",
            })
        );
        let bad_date = json!({
            "entity":"checkout","cartId":"cart-1","expectedVersion":1,
            "orderDate":"2026-02-29","dueDate":"2026-03-05"
        });
        assert_eq!(
            ecommerce_route_command(&bad_date).unwrap_err().code,
            "ECOMMERCE_REQUEST_INVALID"
        );
    }

    #[test]
    fn text_bounds_count_unicode_scalars() {
        let create = |title: String| {
            json!({
                "entity": "listing", "channelId": "channel-1", "productId": "product-1",
                "title": title, "currency": "usd", "price": "12.50"
            })
        };
        assert!(matches!(
            ecommerce_route_command(&create("é".repeat(200))),
            Ok(EcommerceRouteCommand::ListingCreate { .. })
        ));
        assert_eq!(
            ecommerce_route_command(&create("é".repeat(201)))
                .unwrap_err()
                .code,
            "NATIVE_ECOMMERCE_LISTING_REQUEST_INVALID"
        );
        let review = |reason: String| {
            json!({
                "entity": "listing", "id": "listing-1", "action": "publish",
                "expectedVersion": 1, "reason": reason
            })
        };
        assert!(matches!(
            ecommerce_route_command(&review("😀".repeat(2000))),
            Ok(EcommerceRouteCommand::ListingReview { .. })
        ));
        assert_eq!(
            ecommerce_route_command(&review("😀".repeat(2001)))
                .unwrap_err()
                .code,
            "NATIVE_ECOMMERCE_LISTING_REQUEST_INVALID"
        );
    }

    #[test]
    fn non_object_and_unknown_entity_require_an_entity() {
        for input in [json!([]), json!(null), json!({"entity":"mystery"})] {
            assert_eq!(
                ecommerce_route_command(&input).unwrap_err().code,
                "ECOMMERCE_ENTITY_REQUIRED",
                "{input}"
            );
        }
    }
}
