use actix_web::{App, HttpServer, Responder, web};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

static TICKER: &str = "SOL";
static USD: &str = "USD";

#[derive(Clone, Serialize, Deserialize)]
struct Balances {
    map: HashMap<String, f64>,
}

#[derive(Clone, Serialize, Deserialize)]
struct User {
    user_id: String,
    balances: Balances,
}

#[derive(Clone, Serialize, Deserialize)]
struct Order {
    user_id: String,
    price: f64,
    quantity: i64,
}

#[derive(Clone)]
struct AppState {
    users: Arc<Mutex<Vec<User>>>,
    bids: Arc<Mutex<Vec<Order>>>,
    asks: Arc<Mutex<Vec<Order>>>,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
enum Side {
    Bid,
    Ask,
}

#[derive(Deserialize)]
struct OrderReq {
    side: Side,
    price: f64,
    quantity: i64,
    user_id: String,
}

#[derive(Serialize)]
struct OrderRes {
    filled_quantity: i64,
}

#[derive(Serialize)]
struct BalanceRes {
    balances: HashMap<String, f64>,
}

#[derive(Serialize)]
struct DepthLevel {
    side: Side,
    quantity: i64,
}

struct DepthRes {
    depth: HashMap<String, DepthLevel>,
}

fn flip_balance(users: &mut [User], user_id1: &str, user_id2: &str, quantity: i64, price: f64) {
    if user_id1 == user_id2 {
        return;
    }

    let (mut u1_opt, mut u2_opt) = (None, None);
    for u in users.iter_mut() {
        if u.user_id == user_id1 {
            u1_opt = Some(u);
        } else if u.user_id == user_id2 {
            u2_opt = Some(u);
        }
        if u1_opt.is_some() && u2_opt.is_some() {
            break;
        }
    }

    let (Some(u1), Some(u2)) = (u1_opt, u2_opt) else {
        return;
    };

    u1.balances.map.entry(TICKER.to_string()).or_insert(0.0);
    u1.balances.map.entry(TICKER.to_string()).or_insert(0.0);
    u2.balances.map.entry(USD.to_string()).or_insert(0.0);
    u2.balances.map.entry(USD.to_string()).or_insert(0.0);

    *u1.balances.map.get_mut(TICKER).unwrap() -= quantity as f64;
    *u2.balances.map.get_mut(TICKER).unwrap() += quantity as f64;

    *u1.balances.map.get_mut(USD).unwrap() += (quantity as f64) * price;
    *u2.balances.map.get_mut(USD).unwrap() -= (quantity as f64) * price;
}

fn fill_orders(
    side: Side,
    price: f64,
    mut quantity: i64,
    user_id: String,
    users: &mut [User],
    bids: &mut Vec<Order>,
    asks: &mut Vec<Order>,
) -> i64 {
    let mut remaining_qty = quantity;

    if side == Side::Bid {
        let mut i = (asks.len() as isize) - 1;
        while i >= 0 && quantity > 0 {
            let idx = i as usize;
            let ask_price = asks[idx].price;

            if ask_price > price {
                i -= 1;
                continue;
            }

            if asks[idx].quantity > remaining_qty {
                asks[idx].quantity -= remaining_qty;
                flip_balance(
                    users,
                    &asks[idx].user_id,
                    &user_id,
                    remaining_qty,
                    asks[idx].price,
                );
                return 0;
            } else {
                let fill_qty = asks[idx].quantity;
                remaining_qty = asks[idx].quantity;
                remaining_qty -= fill_qty;

                let trade_price = asks[idx].price;
                let seller = asks[idx].user_id.clone();

                asks.pop();

                flip_balance(users, &seller, &user_id, fill_qty, trade_price);

                if remaining_qty == 0 {
                    return 0;
                }

                i -= 1;
            }
        }
    } else {
        let mut i = bids.len() - 1;
        while i > 0 {
            let idx = i;
            if bids[idx].price < price {
                i -= 1;
                continue;
            }

            if bids[idx].quantity > remaining_qty {
                bids[idx].quantity -= remaining_qty;

                flip_balance(users, &user_id, &bids[idx].user_id, remaining_qty, price);
                return 0;
            } else {
                let fill_qty = bids[idx].quantity;
                remaining_qty -= fill_qty;
                let buyer = bids[idx].user_id.clone();

                bids.pop();

                flip_balance(users, &user_id, &buyer, fill_qty, price);

                if remaining_qty == 0 {
                    return 0;
                }
                i -= 1;
            }
        }
    }
    remaining_qty
}

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    // let state = AppState {
    //     users: Mutex::new(USERS.clone()),
    //     bids: Mutex::new(Vec::new()),
    //     asks: Mutex::new(Vec::new()),
    // };

    println!("srever started on http://127.0.0.1:3000");

    HttpServer::new(move || {
        App::new()
            // .app_data(web::Data::new(state.clone()))
            // .route("/order", web::post().to(post_order))
            // .route("/depth", web::get().to(get_depth))
            // .route("/balance/{userId}", web::get().to(get_balance))
            // .route("/quote", web::get().to(get_quote))
    })
    .bind(("127.0.0.1", 3000))?
    .run()
    .await
}
