# Changelog

## Unreleased

- **Privacy key:** `H` hides your funds, quantities, average prices, values and P&L while you share the screen, and `H` again shows them. Forms and order reviews still show their figures, because you check those before you send. The choice is kept for the next start.
- **Watchlist groups:** put rows under headings of your own with `:wl group NAME` in the app, or `teji watchlist group LIST EXCHANGE:SYMBOL NAME`. Without a name, the row leaves its group.
- **Two changes in a row:** after you change an order, a forever order or an alert, you can change it again once its new version has loaded. A second change made before that could undo the first.
- **Editing an alert:** if the alert went off or changed while its form was open, teji asks you to open it again. Saving used to switch it back on.
- **Refreshes:** a failed refresh no longer hides an answer that did arrive, and an older reply no longer replaces newer funds.
- **Circuit limits:** Depth reads them again every 5 minutes, after a reconnect and when you press `r` there or on the watchlist. It used to keep the first ones until you restarted.
- **Alerts that place orders:** the Down arrow stops the price and the trigger at zero.
- **JSON files:** a file saved by Windows PowerShell is read. It used to be called invalid.
- **Scripts:** `teji market cache path` and `info` fail with an error, in JSON with `--json`, when there is no folder for the cache. They used to print plain text and report success.
- **Refused sales:** when Dhan refuses to sell shares and its reason can mean they are not approved for sale, teji names `teji edis approve`.
- **Dry runs:** `teji request` shows a repeated form field without `--json` too. The plain preview left out every field.
- **Signing in:** when Dhan refuses a sign-in, the hint says what to check. It used to name the command that had just failed.
- **Installer:** on macOS and Linux it no longer writes through a link left in the install folder.

## 0.1.2

- **New releases:** the app shows when a newer teji is out, and `teji doctor` says how to update. It asks GitHub once a day and sends nothing about you or your account. Set `"update_check": false` in `tui.json` to stop it.
- **Circuit limits:** the whole watchlist loads in one request, so the limits no longer arrive one row at a time. A failed request is tried again by itself.
- **Installers:** a folder named `teji` in the way is reported. The installer used to say it had finished, without a program you could run.
- **Checking a download:** GitHub keeps a signed record of the workflow that built each file. The README shows how to check it.
- **Disclosed quantity:** a new order must show more than 30% of its quantity, as Dhan asks. teji says so before sending it.
- **Alerts that place orders:** long order lines are no longer cut off under the list.
- **Selling a holding:** `a` on Holdings names `teji edis approve`, which does the same as Dhan's app.
- **Dry runs:** `teji request` shows every value of a repeated form field.
- **Mouse:** moving the pointer no longer redraws a screen that has not changed.

## 0.1.1

Fixes for orders, alerts and prices. Nothing in your setup needs to change.

- **Exits and order changes:** if the position, holding or order behind a ticket has changed, teji sends nothing, shows what changed and asks for another review.
- **Forever orders:** changing one entry no longer sends old values for the others.
- **Stop losses:** looking at super orders and going back keeps the stop-loss type and its trigger.
- **Alerts that place orders:** the level is checked again when you confirm.
- **Selling a holding:** teji says when nothing is free to sell, where it used to fill in one share.
- **Prices:** profit and loss keeps updating from refreshes while the live feed is down.
- **Figures:** a missing previous close shows a dash, and large numbers are no longer cut short.
- **Lists and charts:** the cursor stays on the row you chose, and the chart on the candle you chose.
- **Instrument list:** stopping a download with Ctrl-C no longer leaves files piling up, and `teji market cache clear` removes them all.
- **Small terminals:** the order ticket shows a chosen super order at 80 columns.

## 0.1.0

The first release. teji is an unofficial terminal and command line for Dhan, based on Zerodha's Kite CLI.

- **Full-screen app:** overview, trading, portfolio, option chain, orders and trades, with live prices, charts and depth.
- **Commands:** the same account, orders, market data and options from scripts, with `--json` output.
- **Order safety:** trading is off until you turn it on, and every order needs a review or `--confirm`.
- **Practice mode:** `--practice` uses Dhan's sandbox, where no order is real.
- **Past options:** replay a day and test a strategy on old prices.
- **US stocks:** search, holdings, funds and orders in dollars.

Tested against simulated servers. Try practice mode before you place a real order.
