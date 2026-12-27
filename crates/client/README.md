# teji-client

The library [teji](https://github.com/Anny26022/teji) uses to talk to Dhan. It is part of teji and is not published on crates.io. It is not made, endorsed or supported by Dhan.

- **Typed calls** for holdings, positions, orders, forever orders, alerts, quotes, candles and margins.
- **Lazy `Call<T>` requests.** A call sends nothing until it is awaited.
- **Live feeds** for prices, orders, deep depth and the closing auction, in background tasks that reconnect and subscribe again after a drop.
- **Redacted secrets.** Access tokens never appear in `Debug` output, and error paths carry no query string.

## How it reaches Dhan

The crate started as [kiteconnect-rs](https://github.com/zerodha/kiteconnect-rs), Zerodha's MIT-licensed Rust client, and keeps its request and reply types. A client built with `.dhan()` turns each request into Dhan's v2 API and each reply back into those types. The code for that is in `src/dhan/`. A request Dhan has no equivalent for is refused before anything is sent.

Orders are refused too, unless the client is built with a `TradingSwitch` that is on.

## Read holdings

Make an access token on [Dhan Web](https://web.dhan.co) and pass it with your client ID:

```rust,no_run
use teji_client::{AccessToken, TejiClient, dhan::DHAN_BASE_URL};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dhan = TejiClient::builder("your client ID")
        .access_token(AccessToken::new(std::env::var("DHAN_ACCESS_TOKEN")?)?)
        .dhan()
        .base_url(DHAN_BASE_URL)
        .build()?;
    for holding in dhan.holdings().await? {
        println!("{} {}", holding.tradingsymbol, holding.quantity);
    }
    Ok(())
}
```

Quotes and candles also need Dhan's list of instruments, given with `.dhan_instruments(..)`. teji's own setup is in `src/app/runtime.rs`.

## Follow live prices

The feed names an instrument by one number, made from Dhan's security ID and segment. INFY is 1594 on NSE:

```rust,no_run
use teji_client::dhan::{DhanSegment, dhan_token};
use teji_client::{Mode, TickerEvent};

# async fn example(dhan: teji_client::TejiClient) -> Result<(), Box<dyn std::error::Error>> {
let infy = dhan_token(1594, DhanSegment::NseEq).ok_or("not a security ID")?;
let (ticker, mut events) = dhan.ticker().spawn()?;
ticker.subscribe(&[infy], Mode::Quote)?;

while let Some(event) = events.recv().await {
    match event {
        TickerEvent::Ticks(ticks) => {
            for tick in ticks {
                if let Some(price) = tick.last_price {
                    println!("{} {price}", tick.instrument_token);
                }
            }
        }
        TickerEvent::Reconnecting { reason, delay, .. } => {
            eprintln!("{reason}; trying again in {delay:?}");
        }
        TickerEvent::Closed(reason) => eprintln!("stopped: {reason}"),
        _ => {}
    }
}
# Ok(())
# }
```

- **It reconnects by itself** and asks for the same instruments again.
- **`TickerHandle` can be cloned.** Subscribe, change mode or close from any task. Dropping every handle stops the feed.
- **Read events promptly.** Up to 1,024 wait for you. After that the feed pauses until you catch up, and loses none.
- **One connection takes 5,000 instruments,** and Dhan allows five connections for each account.

## Follow your orders

```rust,no_run
use teji_client::dhan::DHAN_ORDER_UPDATE_URL;
use teji_client::ticker::FeedEvent;

# async fn example(dhan: teji_client::TejiClient) -> Result<(), Box<dyn std::error::Error>> {
let mut updates = dhan.dhan_order_updates(&DHAN_ORDER_UPDATE_URL.parse()?)?;
while let Some(event) = updates.recv().await {
    match event {
        // Something may have changed while it was away, so read the orders too.
        FeedEvent::Connected => println!("{} orders today", dhan.orders().await?.len()),
        FeedEvent::Update(order) => println!("{} {} {}", order.side, order.name, order.status),
        FeedEvent::Reconnecting(reason) => eprintln!("{reason}"),
        FeedEvent::Closed(reason) => eprintln!("stopped: {reason}"),
        _ => {}
    }
}
# Ok(())
# }
```

`dhan_feed` streams 20 or 200 levels of depth and the closing auction in the same way. [How the feeds work](../../docs/architecture.md#live-data) explains the design.

## `Call<T>`

```rust,no_run
# async fn example(dhan: teji_client::TejiClient) -> teji_client::Result<()> {
let holdings = dhan.holdings().await?; // typed: Vec<Holding>
let data = dhan.holdings().raw().await?; // the same reply as serde_json::Value
println!("{:?}", dhan.holdings().request()); // the request, not sent, secrets redacted
# Ok(())
# }
```

## Errors

An answer that refuses the request becomes `Error::Api`, with a kind, a message and the HTTP status.

```rust,no_run
# async fn example(dhan: teji_client::TejiClient) -> teji_client::Result<()> {
match dhan.orders().await {
    Ok(orders) => println!("{} orders", orders.len()),
    Err(err) if err.is_session_expired() => println!("sign in again"),
    Err(teji_client::Error::Api(api)) => eprintln!("{}: {}", api.kind, api.message),
    Err(err) => return Err(err),
}
# Ok(())
# }
```

Never retry an order after an error that leaves its outcome unknown. Check the order book first.

## License

MIT, see [LICENSE](LICENSE). Copyright Zerodha Technology Pvt. Ltd. for kiteconnect-rs, and the teji contributors for the changes.
