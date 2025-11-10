use actix_web::{App, HttpResponse, HttpServer, Responder, web};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex};

static TICKER: &str = "GOOGLE";

#[derive(Clone, Serialize, Deserialize)]
struct User {
    id: String,
    balances: HashMap<String, f64>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Order {
    user_id: String,
    price_cents: i64,
    qty: i64,
}

#[derive(Deserialize)]
struct OrderReq {
    side: String,
    price: f64,
    quantity: i64,
    userId: String,
}

#[derive(Serialize)]
struct OrderResp {
    filledQuantity: i64,
}

#[derive(Serialize)]
struct DepthLevel {
    #[serde(rename = "type")]
    side_type: String,
    price: f64,
    quantity: i64,
}

#[derive(Serialize)]
struct DepthResp {
    bids: Vec<DepthLevel>,
    asks: Vec<DepthLevel>,
}

type PriceLevel = VecDeque<Order>;
type BookSide = BTreeMap<i64, PriceLevel>;

#[derive(Clone)]
struct AppState {
    users: Arc<Mutex<HashMap<String, User>>>,
    bids: Arc<Mutex<BookSide>>,
    asks: Arc<Mutex<BookSide>>,
}

fn dollars_to_cents(p: f64) -> i64 {
    (p * 100.0).round() as i64
}

fn cents_to_dollars(c: i64) -> f64 {
    (c as f64) / 100.0
}

fn ensure_user(users: &mut HashMap<String, User>, id: &str) {
    users.entry(id.to_string()).or_insert_with(|| User {
        id: id.to_string(),
        balances: HashMap::from([("USD".to_string(), 0.0), (TICKER.to_string(), 0.0)]),
    });
}

fn settle_trade(
    users: &mut HashMap<String, User>,
    seller: &str,
    buyer: &str,
    qty: i64,
    price_cents: i64,
) {
    ensure_user(users, seller);
    ensure_user(users, buyer);

    let usd = cents_to_dollars(price_cents) * (qty as f64);

    if let Some(u) = users.get_mut(seller) {
        *u.balances.entry(TICKER.to_string()).or_insert(0.0) -= qty as f64;
        *u.balances.entry("USD".to_string()).or_insert(0.0) += usd;
    }
    if let Some(u) = users.get_mut(buyer) {
        *u.balances.entry(TICKER.to_string()).or_insert(0.0) += qty as f64;
        *u.balances.entry("USD".to_string()).or_insert(0.0) -= usd;
    }
}

fn match_order(
    side: &str,
    mut incoming_qty: i64,
    incoming_user: &str,
    incoming_price_cents: i64,
    users: &mut HashMap<String, User>,
    bids: &mut BookSide,
    asks: &mut BookSide,
) -> i64 {
    if side == "bid" {
        while incoming_qty > 0 {
            let best_ask_price = match asks.keys().next().cloned() {
                Some(p) => p,
                None => break,
            };
            if best_ask_price > incoming_price_cents {
                break;
            }
            let level = asks.get_mut(&best_ask_price).unwrap();
            while incoming_qty > 0 {
                if let Some(mut top) = level.front_mut() {
                    let tradable = top.qty.min(incoming_qty);
                    top.qty -= tradable;
                    incoming_qty -= tradable;

                    let seller = top.user_id.clone();
                    let buyer = incoming_user.to_string();
                    settle_trade(users, &seller, &buyer, tradable, best_ask_price);

                    if top.qty == 0 {
                        level.pop_front();
                    }

                    if level.is_empty() {
                        asks.remove(&best_ask_price);
                        break;
                    }
                } else {
                    asks.remove(&best_ask_price);
                    break;
                }
            }
        }
    } else {
        while incoming_qty > 0 {
            let best_bid_price = match bids.keys().next_back().cloned() {
                Some(p) => p,
                None => break,
            };
            if best_bid_price < incoming_price_cents {
                break;
            }
            let level = bids.get_mut(&best_bid_price).unwrap();
            while incoming_qty > 0 {
                if let Some(mut top) = level.front_mut() {
                    let tradable = top.qty.min(incoming_qty);
                    top.qty -= tradable;
                    incoming_qty -= tradable;

                    let seller = incoming_user.to_string();
                    let buyer = top.user_id.clone();
                    settle_trade(users, &seller, &buyer, tradable, best_bid_price);

                    if top.qty == 0 {
                        level.pop_front();
                    }

                    if level.is_empty() {
                        bids.remove(&best_bid_price);
                        break;
                    }
                } else {
                    bids.remove(&best_bid_price);
                    break;
                }
            }
        }
    }

    incoming_qty
}

fn add_to_book(side: &str, order: Order, bids: &mut BookSide, asks: &mut BookSide) {
    let target = if side == "bid" { bids } else { asks };

    let level = target
        .entry(order.price_cents)
        .or_insert_with(VecDeque::new);
    level.push_back(order);
}

async fn limit_order(data: web::Data<AppState>, req: web::Json<OrderReq>) -> impl Responder {
    let side = req.side.to_lowercase();
    if side != "bid" && side != "ask" {
        return HttpResponse::BadRequest().json(serde_json::json!({
            "error": "side must be 'bid' or 'ask'"
        }));
    }

    let price_cents = dollars_to_cents(req.price);
    let mut users = data.users.lock().unwrap();
    let mut bids = data.bids.lock().unwrap();
    let mut asks = data.asks.lock().unwrap();

    ensure_user(&mut users, &req.userId);

    let remaining = match_order(
        &side,
        req.quantity,
        &req.userId,
        price_cents,
        &mut users,
        &mut bids,
        &mut asks,
    );

    if remaining > 0 {
        add_to_book(
            &side,
            Order {
                user_id: req.userId.clone(),
                price_cents,
                qty: remaining,
            },
            &mut bids,
            &mut asks,
        );
    }

    HttpResponse::Ok().json(OrderResp {
        filledQuantity: req.quantity - remaining,
    })
}

async fn get_depth(data: web::Data<AppState>) -> impl Responder {
    let bids = data.bids.lock().unwrap();
    let asks = data.asks.lock().unwrap();

    let mut bid_levels = Vec::new();
    let mut ask_levels = Vec::new();

    for (price, level) in bids.iter().rev() {
        let total_qty: i64 = level.iter().map(|o| o.qty).sum();
        if total_qty > 0 {
            bid_levels.push(DepthLevel {
                side_type: "bid".to_string(),
                price: cents_to_dollars(*price),
                quantity: total_qty,
            });
        }
    }

    for (price, level) in asks.iter() {
        let total_qty: i64 = level.iter().map(|o| o.qty).sum();
        if total_qty > 0 {
            ask_levels.push(DepthLevel {
                side_type: "ask".to_string(),
                price: cents_to_dollars(*price),
                quantity: total_qty,
            });
        }
    }

    HttpResponse::Ok().json(DepthResp {
        bids: bid_levels,
        asks: ask_levels,
    })
}

async fn get_balance(path: web::Path<String>, data: web::Data<AppState>) -> impl Responder {
    let user_id = path.into_inner();
    let users = data.users.lock().unwrap();

    if let Some(u) = users.get(&user_id) {
        return HttpResponse::Ok().json(&u.balances);
    }

    HttpResponse::Ok().json(serde_json::json!({
        "USD": 0.0,
        TICKER: 0.0
    }))
}

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    let mut users = HashMap::new();
    users.insert(
        "1".to_string(),
        User {
            id: "1".to_string(),
            balances: HashMap::from([(TICKER.to_string(), 10.0), ("USD".to_string(), 50_000.0)]),
        },
    );

    users.insert(
        "2".to_string(),
        User {
            id: "2".to_string(),
            balances: HashMap::from([(TICKER.to_string(), 10.0), ("USD".to_string(), 50_000.0)]),
        },
    );

    let state = AppState {
        users: Arc::new(Mutex::new(users)),
        bids: Arc::new(Mutex::new(BTreeMap::new())),
        asks: Arc::new(Mutex::new(BTreeMap::new())),
    };

    println!("server running on http://127.0.0.1:3000");
    HttpServer::new(move || {
        App::new()
            .app_data(web::Data::new(state.clone()))
            .route("/order", web::post().to(limit_order))
            .route("/depth", web::get().to(get_depth))
            .route("/balance/{userId}", web::get().to(get_balance))
    })
    .bind(("127.0.0.1", 3000))?
    .run()
    .await
}
