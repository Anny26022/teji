#!/usr/bin/env python3
"""Runs teji against a made-up Dhan on this computer: no account, no token, no real order.

    python3 scripts/demo.py                          # the full-screen app
    python3 scripts/demo.py portfolio holdings       # one command
    python3 scripts/demo.py --serve                  # only the server; prints its settings

Prices, holdings and orders are invented. Only the list of instruments is real, and teji
downloads that from Dhan's public site.
"""

import base64, csv, datetime as dt, functools, hashlib, http.server, json, math, os, random, select
import shutil, signal, socketserver, struct, subprocess, sys, tempfile, threading, time
from pathlib import Path

IST = dt.timezone(dt.timedelta(hours=5, minutes=30))
SEGMENTS = {("NSE", "E"): "NSE_EQ", ("BSE", "E"): "BSE_EQ", ("NSE", "D"): "NSE_FNO", ("BSE", "D"): "BSE_FNO",
    ("NSE", "I"): "IDX_I", ("BSE", "I"): "IDX_I", ("MCX", "M"): "MCX_COMM"}
CODES = {"IDX_I": 0, "NSE_EQ": 1, "NSE_FNO": 2, "BSE_EQ": 4, "MCX_COMM": 5, "BSE_FNO": 8}
CLIENT, DAY = "1000000132", 375  # an example ID, and the minutes in a trading day
SHARES = {  # how many, at what cost, and what they are worth now against it
    "INFY": (120, 1462.5, 1.06), "RELIANCE": (80, 1391.2, 1.12), "HDFCBANK": (150, 947.4, 1.04),
    "TCS": (30, 3310.0, 0.94),
    "ITC": (400, 421.8, 0.97), "TITAN": (25, 3388.0, 1.21), "BHARTIARTL": (60, 1874.6, 1.13),
    "SBIN": (200, 806.3, 1.19)}
US_SHARES = [("AAPL", "Apple", "10000025", 4.5, 231.4, 274.2), ("F", "Ford Motor", "10003455", 60, 12.9, 11.6),
    ("FIG", "Figma - Class A", "10003689", 12.25, 14.8, 16.3)]
BASE = {"NIFTY": 26040.0, "BANKNIFTY": 58900.0, "SENSEX": 85100.0, "INDIA VIX": 13.1}


@functools.lru_cache(400_000)
def noise(name, octave, cell):
    """From -1 to 1, and always the same for the same arguments."""
    return int.from_bytes(hashlib.blake2b(f"{name}{octave}{cell}".encode(), digest_size=4).digest()) / 2**31 - 1


@functools.lru_cache(200_000)
def walk(name, at):
    """Noise at every scale from two minutes to two years, like a price has."""
    total = at / DAY * 0.0003
    for octave in range(1, 19):
        period = 1 << octave
        cell, part = divmod(at / period, 1)
        a, b = noise(name, octave, int(cell)), noise(name, octave, int(cell) + 1)
        total += (a + (b - a) * part * part * (3 - 2 * part)) * math.sqrt(period / DAY) * (1.8
            if octave < 6 else 1)
    return total


class Market:
    """Prices that are random but always the same for one instrument and minute."""

    def __init__(self, path):
        self.rows, self.names, self.chains, strikes = {}, {}, {}, {}
        with open(path, newline="") as file:
            for row in csv.DictReader(file):
                segment = SEGMENTS.get((row["EXCH_ID"], row["SEGMENT"]))
                if not segment:
                    continue
                row["segment"] = segment
                self.rows[segment, int(row["SECURITY_ID"])] = row
                if segment in ("NSE_EQ", "IDX_I"):
                    self.names.setdefault(row["UNDERLYING_SYMBOL"], row)
                if row["OPTION_TYPE"] in ("CE", "PE") and segment.endswith("FNO"):
                    key = row["UNDERLYING_SYMBOL"], row["SM_EXPIRY_DATE"][:10]
                    strike = float(row["STRIKE_PRICE"])
                    self.chains.setdefault(key, {}).setdefault(strike, {})[row["OPTION_TYPE"]] = row
                    strikes.setdefault(row["UNDERLYING_SYMBOL"], set()).add(strike)
        self.base = {name: sorted(all)[len(all) // 2] * 1.004 for name, all in strikes.items()}
        self.base |= BASE | {name: cost * worth for name, (_, cost, worth) in SHARES.items()}
        self.started = time.time()
        self.anchor = self.minute()

    def minute(self, at=None):
        """The trading minutes since 2020, up to the last one that has traded."""
        at = at or dt.datetime.now(IST)
        while at.weekday() > 4 or at.strftime("%m-%d") == "12-25" or at.hour * 60 + at.minute < 556:
            at = (at - dt.timedelta(days=1)).replace(hour=15, minute=29)
        days = (at.date() - dt.date(2020, 1, 6)).days
        return (days // 7 * 5 + days % 7) * DAY + min(at.hour * 60 + at.minute - 555, DAY - 1)

    @staticmethod
    def when(minute):
        day, rest = divmod(minute, DAY)
        date = dt.date(2020, 1, 6) + dt.timedelta(days=day // 5 * 7 + day % 5)
        return int(dt.datetime(date.year, date.month, date.day, 9, 15, tzinfo=IST).timestamp()) + rest * 60

    def spot(self, name, at):
        base = self.base.get(name) or 80 + int(hashlib.md5(name.encode()).hexdigest()[:4], 16) / 25
        swing = 0.0045 if name in BASE else 0.009
        return base * math.exp(swing * (walk(name, at) - walk(name, self.anchor)))

    def price(self, row, at):
        spot = self.spot(row["UNDERLYING_SYMBOL"], at)
        kind = row["OPTION_TYPE"]
        if kind not in ("CE", "PE"):
            if row["segment"] == "IDX_I":
                return round(spot, 2)
            return round(spot * (1 if row["segment"].endswith("EQ") else 1.004) * 10) / 10
        return max(0.05, round(self.option(row, spot, at)[0] * 20) / 20)

    def option(self, row, spot, at):
        """Black-Scholes: price, delta, gamma, theta, vega and IV."""
        strike, call = float(row["STRIKE_PRICE"]), row["OPTION_TYPE"] == "CE"
        expiry = dt.datetime.fromisoformat(row["SM_EXPIRY_DATE"][:10] + "T15:30:00+05:30").timestamp()
        years = max(expiry - self.when(int(at)), 1800) / 31_536_000
        iv = 0.118 + 0.9 * math.log(strike / spot) ** 2 - 0.12 * math.log(strike / spot)
        wide = iv * math.sqrt(years)
        d1 = (math.log(spot / strike) + 0.065 * years) / wide + wide / 2
        n = lambda x: (1 + math.erf(x / math.sqrt(2))) / 2
        slope, held = math.exp(-d1 * d1 / 2) / math.sqrt(2 * math.pi), strike * math.exp(-0.065 * years)
        sign = 1 if call else -1
        value = sign * (spot * n(sign * d1) - held * n(sign * (d1 - wide)))
        theta = (-spot * slope * iv / 2 / math.sqrt(years) - sign * 0.065 * held * n(sign * (d1 - wide))) / 365
        return value, n(d1) - (not call), slope / spot / wide, theta, spot * slope * math.sqrt(
            years) / 100, iv * 100

    def now(self):
        """Prices go on moving after the market closes, or a demo would stand still."""
        return self.anchor + (time.time() - self.started) / 30

    def bar(self, row, start, size, points=6):
        """Open, high, low, close and volume."""
        steps = [self.price(row, start + size * i / points) for i in range(points + 1)]
        odd = random.Random(f"{row['SECURITY_ID']}{start}")
        reach = (max(steps) - min(steps)) * 0.12
        busy = 1 + 1.5 * abs((start % DAY) / DAY - 0.5) * 2 if size < DAY else 1
        return (steps[0], round(max(steps) + reach * odd.random(), 2),
            round(min(steps) - reach * odd.random(), 2),
            steps[-1], 0 if row["segment"] == "IDX_I" else int(9_000 * size * busy * odd.uniform(0.5, 1.6)))

    def quote(self, row):
        now = self.now()
        today = self.anchor // DAY * DAY
        first, high, low, _, volume = self.bar(row, today, max(self.anchor - today, 1), 12)
        last = self.price(row, now)
        oi = self.open_interest(row) if row["segment"].endswith("FNO") else 0
        return {"last": last, "open": first, "high": max(high, last), "low": min(low, last), "volume": volume,
            "close": self.price(row, today - 1), "oi": oi}

    def open_interest(self, row, day=0):
        odd = random.Random(f"{row['SECURITY_ID']}{day}")
        if row["OPTION_TYPE"] not in ("CE", "PE"):
            return odd.randrange(9_000, 20_000) * 75
        strike, spot = float(row["STRIKE_PRICE"]), self.spot(row["UNDERLYING_SYMBOL"], self.anchor)
        away = (strike / spot - 1) * (1 if row["OPTION_TYPE"] == "CE" else -1)
        lots = 90_000 * math.exp(-((away - 0.009) / 0.02) ** 2) * (1.7 if strike % 500 == 0 else 1)
        return int(lots * odd.uniform(0.7, 1.3) * (0.8 if day else 1)) * 75

    def depth(self, last, count, seed):
        odd, tick = random.Random(seed), 0.05 if last < 5_000 else 0.5
        side = lambda sign: [
            (round(last + sign * tick * (i + 1), 2), odd.randrange(40, 900) * (i + 2), odd.randrange(2, 40))
            for i in range(count)]
        return side(-1), side(1)


def day(away, how):
    return (dt.datetime.now(IST) + dt.timedelta(days=away)).strftime(how)


def stamp(minute):
    return dt.datetime.fromtimestamp(Market.when(minute), IST).strftime("%Y-%m-%d %H:%M:%S")


class Dhan:
    """The account, and Dhan's answers."""

    def __init__(self, market):
        self.market = market
        self.next = 112612240007
        today = market.anchor // DAY * DAY
        self.us_orders = []
        self.orders = [
            self.order("INFY", "BUY", 20, "TRADED", today + 12, 0.998),
            self.order("RELIANCE", "SELL", 15, "TRADED", today + 47, 1.002),
            self.order("TCS", "BUY", 10, "PENDING", today + 95, 0.985),
            self.order("ITC", "SELL", 100, "PENDING", today + 140, 1.02),
            self.order("SBIN", "BUY", 50, "CANCELLED", today + 171, 0.97),
        ]

    def named(self, name):
        return self.market.names[name]

    def order(self, name, side, quantity, status, at, factor=1.0, row=None, **more):
        row = row or self.named(name)
        price = round(self.market.price(row, at) * factor, 1)
        done = status == "TRADED"
        self.next += 1
        return {"dhanClientId": CLIENT, "orderId": str(self.next),
            "exchangeOrderId": f"11000000{self.next % 10**8}",
            "orderStatus": status, "transactionType": side, "exchangeSegment": row["segment"],
            "productType": "CNC",
            "orderType": "LIMIT", "validity": "DAY",
            "tradingSymbol": row["SYMBOL_NAME"] if row["segment"].endswith("FNO") else name,
            "securityId": row["SECURITY_ID"], "quantity": quantity, "filledQty": quantity if done else 0,
            "remainingQuantity": 0 if done else quantity, "price": price, "triggerPrice": 0.0,
            "averageTradedPrice": price if done else 0.0, "createTime": stamp(at), "updateTime": stamp(at),
            "exchangeTime": stamp(at), "omsErrorDescription": ""} | more

    def position(self, row, quantity, factor):
        last = self.market.price(row, self.market.now())
        paid, size = round(last * factor * 20) / 20, abs(quantity)
        long = quantity > 0
        value = round(paid * size, 2)
        return {"dhanClientId": CLIENT, "tradingSymbol": row["SYMBOL_NAME"], "securityId": row["SECURITY_ID"],
            "positionType": "LONG" if long else "SHORT", "exchangeSegment": row["segment"],
            "productType": "MARGIN",
            "costPrice": paid, "netQty": quantity, "realizedProfit": 0.0,
            "unrealizedProfit": round((last - paid) * quantity, 2),
            "multiplier": 1, "buyAvg": paid * long, "buyQty": size * long, "sellAvg": paid * (not long),
            "sellQty": size * (not long),
            "carryForwardBuyQty": 0, "carryForwardSellQty": 0, "dayBuyQty": size * long,
            "daySellQty": size * (not long),
            "dayBuyValue": value * long, "daySellValue": value * (not long),
            "drvExpiryDate": row["SM_EXPIRY_DATE"],
            "drvOptionType": {"CE": "CALL", "PE": "PUT"}.get(row["OPTION_TYPE"], "NA"),
            "drvStrikePrice": float(row["STRIKE_PRICE"] or 0)}

    def chain(self, name, expiry=None):
        """The nearest expiry that has not passed, unless one is named."""
        today = time.strftime("%Y-%m-%d")
        dates = sorted(date for of, date in self.market.chains if of == name and date >= today)
        date = expiry if expiry in dates else dates[0]
        return date, self.market.chains[name, date]

    def positions(self):
        chain = self.chain("NIFTY")[1]
        at = min(chain, key=lambda strike: abs(strike - self.market.spot("NIFTY", self.market.anchor)))
        lot = int(float(chain[at]["CE"]["LOT_SIZE"]))
        return [self.position(chain[at]["CE"], -lot, 1.12), self.position(chain[at]["PE"], -lot, 1.07),
            self.position(chain[at + 500]["CE"], lot, 1.2), self.position(chain[at - 500]["PE"], lot, 0.94)]

    def past_trades(self, start, page):
        if int(page):
            return []
        trades = []
        for back, name, side, quantity in [(3, "TITAN", "BUY", 25), (6, "HDFCBANK", "BUY", 50),
                (9, "INFY", "SELL", 40), (14, "SBIN", "BUY", 100),
                (18, "TCS", "BUY", 10), (22, "ITC", "SELL", 200), (27, "RELIANCE", "BUY", 30)]:
            at = self.market.anchor // DAY * DAY - back * DAY + 31 * back % DAY
            if stamp(at)[:10] < start:
                continue
            row = self.order(name, side, quantity, "TRADED", at)
            value = quantity * row["price"]
            trades.append(row | {"exchangeTradeId": str(50012000 + back),
                "customSymbol": self.named(name)["DISPLAY_NAME"], "tradedQuantity": quantity,
                "tradedPrice": row["price"], "isin": self.named(name)["ISIN"], "instrument": "EQUITY",
                "sebiTax": round(value * 1e-6, 2),
                "stt": round(value * 0.001, 2), "brokerageCharges": 0.0, "serviceTax": round(value * 5e-6, 2),
                "stampDuty": round(value * 0.00015 * (side == "BUY"), 2),
                "exchangeTransactionCharges": round(value * 2.97e-5, 2), "drvExpiryDate": "NA",
                "drvOptionType": "NA", "drvStrikePrice": 0.0})
        return trades

    def candles(self, body, daily):
        market = self.market
        row = market.rows[body["exchangeSegment"], int(body["securityId"])]
        size = DAY if daily else int(body.get("interval", 1))
        moment = lambda text, end: market.minute(dt.datetime.fromisoformat(text[:10] + end).replace(tzinfo=IST))
        first = moment(body["fromDate"], "T09:16:00") // DAY * DAY
        last = min(moment(body["toDate"], "T15:29:00"), market.anchor)
        starts = [at for day in range(first, last + 1, DAY)
            for at in range(day, min(day + DAY, last + 1), size)]
        bars = [market.bar(row, at, min(size, DAY - at % DAY), 6 if daily else 3) for at in starts]
        columns = dict(zip(["open", "high", "low", "close", "volume"], map(list, zip(*bars)))) if bars else {}
        return columns | {"timestamp": [market.when(at) - at % DAY * 60 * daily for at in starts],
            "open_interest": [0] * len(bars)}

    def past_option(self, body):
        """One day of an option that follows the price, as Dhan's rolling data does."""
        call, day = body["drvOptionType"] == "CALL", self.market.minute(
            dt.datetime.fromisoformat(body["fromDate"] + "T09:16:00+05:30")) // DAY * DAY
        segment = "IDX_I" if body["instrument"] == "OPTIDX" else "NSE_EQ"
        name = self.market.rows[segment, int(body["securityId"])]["UNDERLYING_SYMBOL"]
        gap = 50 if segment == "IDX_I" else 20
        expiry = dt.date.fromisoformat(body["fromDate"]) + dt.timedelta(
            days=(1 - dt.date.fromisoformat(body["fromDate"]).weekday()) % 7)
        out, step = {key: []
            for key in ("open", "high", "low", "close", "volume", "iv", "oi", "spot", "strike",
                "timestamp")}, int(body.get("interval", 1))
        for at in range(day, day + DAY, step):
            spot = self.market.spot(name, at)
            strike = (round(spot / gap) + int(body["strike"][3:] or 0)) * gap
            row = {"STRIKE_PRICE": strike, "OPTION_TYPE": "CE" if call else "PE", "SM_EXPIRY_DATE": str(expiry)}
            prices = [round(self.market.option(row, self.market.spot(name, at + step * i / 3), at)[0], 2)
                for i in range(4)]
            bar = (prices[0], max(prices), min(prices), prices[-1], 20_000 + at * 7919 % 97_000, 12.4,
                4_200_000 + at % DAY * 900, round(spot, 2), strike, self.market.when(at))
            for key, value in zip(out, bar):
                out[key].append(value)
        return {"data": {"ce": out if call else None, "pe": None if call else out}}

    def option_chain(self, body):
        market, name = self.market, market_name(self.market, body)
        spot, now, chain = market.spot(name, market.now()), market.now(), self.chain(name, body["Expiry"])[1]
        rows = {}
        for strike, legs in chain.items():
            rows[f"{strike:.6f}"] = both = {}
            for kind, row in legs.items():
                _, delta, gamma, theta, vega, iv = market.option(row, spot, now)
                last = market.price(row, now)
                both[kind.lower()] = {"security_id": int(row["SECURITY_ID"]), "last_price": last,
                    "implied_volatility": iv, "oi": market.open_interest(row),
                    "previous_oi": market.open_interest(row, 1),
                    "previous_close_price": market.price(row, market.anchor // DAY * DAY - 1),
                    "volume": market.open_interest(row, 2) * 3,
                    "top_bid_price": last - 0.05, "top_ask_price": last + 0.05,
                    "greeks": {"delta": delta, "gamma": gamma, "theta": theta, "vega": vega}}
        return {"status": "success", "data": {"last_price": round(spot, 2), "oc": rows}}

    def quotes(self, body, kind):
        out = {}
        for segment, numbers in body.items():
            for number in numbers:
                row = self.market.rows.get((segment, int(number)))
                if not row:
                    continue
                q = self.market.quote(row)
                buy, sell = self.market.depth(q["last"], 5, int(time.time()))
                level = lambda side: [{"price": p, "quantity": n, "orders": c} for p, n, c in side]
                out.setdefault(segment,
                    {})[str(number)] = {"last_price": q["last"]} | ({}
                        if kind == "ltp" else {"ohlc": {k: q[k] for k in ("open", "high", "low", "close")}}) | (
                            {} if kind != "quote" else {"volume": q["volume"], "oi": q["oi"],
                                "net_change": round(q["last"] - q["close"], 2),
                                "average_price": round((q["high"] + q["low"]) / 2, 2),
                                "last_quantity": 10, "last_trade_time": time.strftime("%d/%m/%Y %H:%M:%S"),
                                "buy_quantity": 184_000, "sell_quantity": 201_000,
                                "upper_circuit_limit": round(q["close"] * 1.1, 1),
                                "lower_circuit_limit": round(q["close"] * 0.9, 1),
                                "depth": {"buy": level(buy), "sell": level(sell)}})
        return {"status": "success", "data": out}

    def answer(self, method, path, body):
        """The answer, or None for a path that the demo does not have."""
        parts = path.split("?")[0].removeprefix("/v2/").split("/")
        now, market = self.market.now(), self.market
        match method, parts:
            case "GET", ["profile"]:
                return {"dhanClientId": CLIENT, "tokenValidity": day(1, "%d/%m/%Y 09:00"),
                    "activeSegment": "Equity, Derivative", "ddpi": "Active", "mtf": "Active",
                    "dataPlan": "Active", "dataValidity": day(25, "%Y-%m-%d 09:00:00.0")}
            case "GET", ["fundlimit"]:
                return {"dhanClientId": CLIENT, "availabelBalance": 412_650.4, "sodLimit": 640_000.0,
                    "collateralAmount": 0.0, "receiveableAmount": 0.0, "utilizedAmount": 227_349.6,
                    "blockedPayoutAmount": 0.0, "withdrawableBalance": 412_650.4}
            case "GET", ["holdings"]:
                return [{"exchange": "ALL", "tradingSymbol": name,
                    "securityId": self.named(name)["SECURITY_ID"], "isin": self.named(name)["ISIN"],
                    "totalQty": quantity, "dpQty": quantity, "t1Qty": 0,
                    "mtf_t1_qty": 0, "mtf_qty": 0, "availableQty": quantity, "collateralQty": 0,
                    "avgCostPrice": cost, "lastTradedPrice": market.price(self.named(name), now)} for name,
                    (quantity, cost, _) in SHARES.items()]
            case "GET", ["positions"]:
                return self.positions()
            case "GET", ["orders"]:
                return self.orders
            case "GET", ["orders", number]:
                return next((order for order in self.orders if order["orderId"] == number), None)
            case "GET", ["trades"]:
                return [order | {"exchangeTradeId": order["orderId"][-8:], "tradedQuantity": order["filledQty"],
                    "tradedPrice": order["averageTradedPrice"]} for order in self.orders if order["filledQty"]]
            case "GET", ["trades", start, _, page]:
                return self.past_trades(start, page)
            case "GET", ["globalstocks", "holdings"]:
                return [{"tradingSymbol": symbol, "displayName": name, "securityId": number,
                    "quantity": quantity, "avgCostPrice": cost, "ltp": last, "prevClose": last,
                    "costValue": quantity * cost, "currentValue": quantity * last,
                    "gainValue": round(quantity * (last - cost), 2)} for symbol, name, number, quantity, cost,
                    last in US_SHARES]
            case "GET", ["globalstocks", "orders"]:
                return self.us_orders
            case "POST", ["globalstocks", "orders"]:
                symbol, name = next(((row[0], row[1]) for row in US_SHARES if row[2] == body["securityId"]),
                    (body["securityId"], ""))
                self.us_orders.append(body | {"orderId": f"12261226{len(self.us_orders):05}",
                    "orderStatus": "PENDING", "tradingSymbol": symbol, "displayName": name,
                    "createTime": stamp(market.anchor)})
                return self.us_orders[-1]
            case "DELETE", ["globalstocks", "orders", number]:
                order = next(order for order in self.us_orders if order["orderId"] == number)
                order["orderStatus"] = "CANCELLED"
                return order
            case "GET", ["globalstocks", "fundlimit"]:
                return {"availableCash": 1_240.5, "actualCash": 1_240.5, "settledCash": 1_000.0,
                    "unsettledCash": 240.5, "marginUtilized": 0}
            case "GET", ["globalstocks", "marketstatus"]:
                return {"marketOpenTime": "09:30", "marketCloseTime": "16:00", "status": "OPEN"}
            case "GET", ["super", "orders"]:
                leg = lambda name, price, trigger: {"legName": name, "orderStatus": "PENDING",
                    "orderType": "LIMIT", "quantity": 25, "remainingQuantity": 25, "price": price,
                    "triggerPrice": trigger}
                entry = self.order("BHARTIARTL", "BUY", 25, "TRADED", market.anchor // DAY * DAY + 60)
                return [entry | {"orderId": "112612240001", "legName": "ENTRY_LEG", "trailingJump": 5,
                    "legDetails": [leg("TARGET_LEG", round(entry["price"] * 1.03, 1), 0),
                        leg("STOP_LOSS_LEG", 0, round(entry["price"] * 0.985, 1))]}]
            case "GET", ["forever", "orders"]:
                rows = [self.order(name, side, quantity, "PENDING", market.anchor - 900, factor) for name, side,
                    quantity, factor in [("TITAN", "SELL", 10, 1.08), ("HDFCBANK", "BUY", 60, 0.93)]]
                return [row | {"orderType": "SINGLE", "triggerPrice": row["price"], "legName": "ENTRY_LEG"}
                    for row in rows]
            case "GET", ["alerts", "orders"]:
                condition = {"comparisonType": "PRICE_WITH_VALUE", "exchangeSegment": "NSE_EQ",
                    "securityId": self.named("INFY")["SECURITY_ID"], "indicatorName": "", "timeFrame": "DAY",
                    "operator": "CROSSING_DOWN",
                    "comparingValue": round(self.market.base["INFY"] * 0.95), "comparingIndicatorName": "",
                    "expDate": day(90, "%Y-%m-%d"), "frequency": "ONCE", "userNote": "Buy the dip"}
                order = {"transactionType": "BUY", "exchangeSegment": "NSE_EQ", "productType": "CNC",
                    "orderType": "LIMIT", "securityId": self.named("INFY")["SECURITY_ID"], "quantity": 10,
                    "validity": "DAY", "price": str(condition["comparingValue"]), "discQuantity": "0",
                    "triggerPrice": "0"}
                return [{"alertId": "1100000123", "alertStatus": "ACTIVE",
                    "createdTime": stamp(market.anchor - 500), "triggeredTime": "", "lastPrice": 0,
                    "condition": condition, "orders": [order]}]
            case "GET", ["ip", "getIP"]:
                return {"primaryIP": "203.0.113.7", "detectedIP": "203.0.113.7", "ordersAllowed": True}
            case "GET", ["killswitch"]:
                return {"dhanClientId": CLIENT, "killSwitchStatus": "DEACTIVATE"}
            case "GET", ["pnlExit"]:
                return {"pnlExitStatus": "INACTIVE"}
            case "GET", ["ledger"]:
                return [{"dhanClientId": CLIENT, "narration": text, "voucherdate": date,
                    "exchange": "NSE-EQUITY", "voucherdesc": kind, "vouchernumber": str(202612010000 + i),
                    "debit": debit, "credit": credit, "runbal": balance}
                    for i, (date, text, kind, debit, credit,
                        balance) in enumerate(
                            [(day(-25, "%b %d, %Y"), "FUNDS DEPOSITED", "PAYIN", "0.00", "300000.00",
                                "655120.10"), (day(-17, "%b %d, %Y"), "TRADES EXECUTED", "PROVISIONAL",
                                    "46210.40", "0.00", "608909.70"),
                                (day(-10, "%b %d, %Y"), "TRADES EXECUTED", "PROVISIONAL", "0.00", "56090.30",
                                    "665000.00"), (day(-5, "%b %d, %Y"), "FUNDS WITHDRAWAL", "PAYOUT",
                                        "25000.00", "0.00", "640000.00")])]
            case "POST", ["orders"]:
                row = market.rows[body["exchangeSegment"], int(body["securityId"])]
                last, price = market.price(row, now), float(body.get("price") or 0)
                fills = not price or (price >= last if body["transactionType"] == "BUY" else price <= last)
                order = self.order(row["UNDERLYING_SYMBOL"], body["transactionType"], int(body["quantity"]),
                    "TRADED" if fills else "PENDING", market.anchor, 1, row)
                self.orders.append(order
                    | {"price": price, "productType": body["productType"], "orderType": body["orderType"],
                        "averageTradedPrice": last if fills else 0.0,
                        "correlationId": body.get("correlationId")})
                return {"orderId": order["orderId"], "orderStatus": "TRANSIT"}
            case "DELETE", ["orders", number]:
                for order in self.orders:
                    if order["orderId"] == number:
                        order["orderStatus"] = "CANCELLED"
                return {"orderId": number, "orderStatus": "CANCELLED"}
            case "POST", ["margincalculator"]:
                need = round(float(body.get("price") or 0) * int(body["quantity"]), 2)
                return {"totalMargin": need, "spanMargin": 0.0, "exposureMargin": 0.0,
                    "availableBalance": 412_650.4, "variableMargin": need, "insufficientBalance": 0.0,
                    "brokerage": 0.0, "leverage": "1.00"}
            case "POST", ["marketfeed", kind]:
                return self.quotes(body, kind)
            case "POST", ["charts", "rollingoption"]:
                return self.past_option(body)
            case "POST", ["charts", kind]:
                return self.candles(body, kind == "historical")
            case "POST", ["optionchain"]:
                return self.option_chain(body)
            case "POST", ["data", "marketmovers"]:
                rows = [market.names[name] for name in market.base
                    if name in market.names and market.names[name]["segment"] == "NSE_EQ"]
                rows = [(row, market.quote(row)) for row in rows]
                rows.sort(key=lambda pair: pair[1]["last"] / pair[1]["close"],
                    reverse="LOSERS" not in body["category"])
                return {"data": [{"securityId": row["SECURITY_ID"], "exchangeSegment": "NSE_EQ",
                    "tradingSymbol": row["UNDERLYING_SYMBOL"], "displayName": row["DISPLAY_NAME"],
                    "instrument": "EQUITY", "ltp": q["last"],
                    "change": round(q["last"] - q["close"], 2),
                    "changePercent": round((q["last"] / q["close"] - 1) * 100, 2), "volume": q["volume"],
                    "tradedValue": q["volume"] * q["last"]} for row, q in rows[:25]]}
            case "POST", ["data", "companyinfo"]:
                return {"securityId": body.get("securityId"),
                    "data": {"CO": {"MARKET_CAP": "618420.5", "INDUSTRY": "IT - Software",
                        "SECTOR": "Information Technology", "DIVIDEND_YIELD": "2.8", "EPS": "64.3",
                        "EBITDA": "41200", "BOOK_VALUE": "231.4", "FIFTY_TWO_WEEK_HIGH": "1880",
                        "FIFTY_TWO_WEEK_LOW": "1307"}}}
            case "POST", ["data", "newsheadline"]:
                return {"data": {"latestNews": [
                    {"newsObject": {"overallSentiment": mood, "title": title, "text": "Made up for the demo."},
                        "category": "COMPANIES", "publishDate": stamp(market.anchor - i * 40),
                        "stockName": name, "displaySymbol": name}
                    for i, (name, mood, title) in enumerate(
                        [("INFY", "POSITIVE", "Example headline: a new order is announced"),
                            ("TITAN", "NEUTRAL", "Example headline: stores opened this quarter")])]}}


def market_name(market, body):
    return market.rows[body["UnderlyingSeg"], int(body["UnderlyingScrip"])]["UNDERLYING_SYMBOL"]


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    rbufsize = 0  # what a buffer holds back, select() does not see

    def log_message(self, *_):
        pass

    def handle_any(self):
        if self.headers.get("Upgrade", "").lower() == "websocket":
            return self.websocket()
        size = int(self.headers.get("content-length") or 0)
        body = json.loads(self.exactly(size) or "null")
        answer = self.server.dhan.answer(self.command, self.path, body)
        missing = {"errorType": "Demo", "errorCode": "DEMO", "errorMessage": "the demo does not have this"}
        out = json.dumps(missing if answer is None else answer).encode()
        self.send_response(404 if answer is None else 200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(out)))
        self.end_headers()
        self.wfile.write(out)

    do_GET = do_POST = do_PUT = do_DELETE = handle_any

    def websocket(self):
        """The price, order and depth feeds. The path says which."""
        key = self.headers["Sec-WebSocket-Key"] + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
        self.send_response(101)
        self.send_header("Upgrade", "websocket")
        self.send_header("Connection", "Upgrade")
        self.send_header("Sec-WebSocket-Accept", base64.b64encode(hashlib.sha1(key.encode()).digest()).decode())
        self.end_headers()
        self.close_connection = True
        wanted, market = {}, self.server.dhan.market
        try:
            while True:
                while select.select([self.connection], [], [], 0.5)[0]:
                    message = self.receive()
                    if message is None:
                        return
                    asked = message.get("InstrumentList") or ([message] if "SecurityId" in message else [])
                    for item in asked:
                        found = item["ExchangeSegment"], int(item["SecurityId"])
                        wanted.pop(found, None) if message["RequestCode"] % 2 == 0 else wanted.update(
                            {found: False})
                for found, known in list(wanted.items()):
                    if row := market.rows.get(found):
                        self.send(self.packets(market, row, not known))
                        wanted[found] = True
        except OSError:
            return

    def packets(self, market, row, first):
        code, number, q = CODES[row["segment"]], int(row["SECURITY_ID"]), market.quote(row)
        if self.path.startswith("/deep"):
            sides = market.depth(q["last"], 20, int(time.time() * 2) + number)
            head = lambda kind: struct.pack("<HBBiI", 332, kind, code, number, 20)
            return [head(kind) + b"".join(struct.pack("<dII", *level) for level in side) for kind,
                side in zip((41, 51), sides)]
        buy, sell = market.depth(q["last"], 5, int(time.time() * 2) + number)
        traded = struct.pack("<fHIfIII", q["last"], 10, int(time.time()), (q["high"] + q["low"]) / 2,
            q["volume"], 201_000, 184_000)
        prices = struct.pack("<ffff", q["open"], q["close"], q["high"], q["low"])
        if row["segment"] == "IDX_I":  # an index has no orders of its own
            full = struct.pack("<BHBI", 4, 50, code, number) + traded + prices
        else:
            full = struct.pack("<BHBI", 8, 162, code, number) + traded + struct.pack("<III",
                *[q["oi"]] * 3) + prices
            full += b"".join(struct.pack("<IIHHff", b[1], s[1], b[2], s[2], b[0], s[0]) for b,
                s in zip(buy, sell))
        close = struct.pack("<BHBIfI", 6, 16, code, number, q["close"], q["oi"])
        return [close, full] if first else [full]

    def send(self, messages):
        for data in messages:
            size = bytes([len(data)]) if len(data) < 126 else b"\x7e" + struct.pack(">H", len(data))
            self.wfile.write(b"\x82" + size + data)

    def exactly(self, size):
        data = b""
        while len(data) < size and (more := self.rfile.read(size - len(data))):
            data += more
        return data

    def receive(self):
        head = self.exactly(2)
        if len(head) < 2 or head[0] & 15 == 8:
            return None
        size = head[1] & 127
        if size > 125:
            size = struct.unpack(">H" if size == 126 else ">Q", self.exactly(2 if size == 126 else 8))[0]
        mask, data = self.exactly(4), self.exactly(size)
        text = bytes(byte ^ mask[i % 4] for i, byte in enumerate(data))
        return json.loads(text) if head[0] & 15 == 1 else {}


class Server(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True


def instruments(teji, env):
    """Where teji keeps Dhan's list of instruments, which it downloads when needed."""
    subprocess.run([teji, "market", "resolve", "NSE:INFY"], env=env, check=True, stdout=subprocess.DEVNULL)
    caches = [os.environ.get("XDG_CACHE_HOME"), Path.home() / "Library/Caches", Path.home() / ".cache",
        os.environ.get("LOCALAPPDATA")]
    return next(path for cache in caches if cache and (path := Path(cache) / "teji/instruments.json").exists())


def start(folder, teji):
    """Starts the server. Returns the environment that points teji at it, and keeps teji
    away from your own settings and cache."""
    server = Server(("127.0.0.1", 0), Handler)
    root = f"127.0.0.1:{server.server_port}"
    env = {key: value for key, value in os.environ.items() if not key.startswith("TEJI_")}
    env |= {"TEJI_CONFIG": f"{folder}/config.json", "TEJI_API_ROOT": f"http://{root}",
        "TEJI_ACCESS_TOKEN": "demo", "TEJI_USER_ID": CLIENT,
        "TEJI_TICKER_URL": f"ws://{root}/feed", "TEJI_ORDER_UPDATE_URL": f"ws://{root}/orders",
        "TEJI_FEED_URL": f"ws://{root}/deep"}
    listed = instruments(teji, env)
    env |= {"HOME": folder, "XDG_CONFIG_HOME": f"{folder}/.config", "XDG_CACHE_HOME": f"{folder}/.cache"}
    (cache := Path(folder, ".cache/teji")).mkdir(parents=True)
    for path in listed.parent.glob("instruments.*"):
        (cache / path.name).symlink_to(path)
    server.dhan = Dhan(Market(listed))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return env


def prepare(teji, env):
    """Turns on orders, which only the made-up account gets, and fills a watchlist."""
    quiet = dict(env=env, check=True, stdout=subprocess.DEVNULL)
    subprocess.run([teji, "trading", "on"], **quiet)
    for name in SHARES:
        subprocess.run([teji, "watchlist", "add", "Watchlist 1", f"NSE:{name}", "--confirm"], **quiet)


def main():
    teji = os.environ.get("TEJI") or shutil.which("teji") or str(
        Path(__file__).parent.parent / "target/debug/teji")
    folder = tempfile.mkdtemp(prefix="teji-demo-")
    try:
        env = start(folder, teji)
        if sys.argv[1:] == ["--serve"]:
            print("\n".join(f"export {key}={value}" for key,
                value in env.items() if key.startswith(("TEJI_", "XDG_")) or key == "HOME"), flush=True)
            signal.pause()
        if len(sys.argv) == 1:
            prepare(teji, env)
        return subprocess.run([teji, *sys.argv[1:]], env=env).returncode
    except KeyboardInterrupt:
        return 130
    finally:
        shutil.rmtree(folder, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
