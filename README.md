<a href="https://fullstacc.fun"><img src="https://fullstacc.fun/hero.svg" alt="FullStacc Radio — Night Shift 24/7. Listen live." width="100%"></a>

▶ **[Listen live — FullStacc Radio 24/7](https://fullstacc.fun)** · [Embed the player](https://fullstacc.fun/embed) · [Stream URL](https://fullstacc.fun/stream)

---

# Binary Oracle Pair with Switchboard Integration

This repository contains a Solana program that implements a binary oracle pair (BOP) mechanism with Switchboard on-demand oracle integration.

## Features

- Create binary oracle pair pools where users can speculate on future price movements
- Use Switchboard oracles to resolve outcomes automatically without requiring a human decider
- Dynamic token pricing based on oracle data:
  - PASS tokens increase in value as the asset approaches the target price
  - FAIL tokens decrease in value as the asset approaches the target price
- Withdraw tokens before resolution with price based on current oracle state
- Final resolution based on oracle data at specified timestamp

## How it Works

1. The pool initializes with a specific oracle feed (like BTC/USD, SOL/USD, etc.)
2. The pool records the initial price and sets a target price change (e.g., +5%)
3. Users deposit tokens and receive an equal amount of PASS and FAIL tokens
4. During the trading period, users can redeem tokens with prices reflecting the current probability of outcome:
   - PASS tokens are worth more as the price gets closer to the target
   - FAIL tokens are worth more as the price moves away from the target
5. At the resolution timestamp, the oracle data is used to determine the winner:
   - If the price changed by at least the target amount, PASS tokens win
   - Otherwise, FAIL tokens win
6. After resolution, winning tokens are redeemable 1:1 for the deposit token

## Usage

### Building the Program

```bash
cd program
cargo build-sbf
```

### Running the Example

```bash
npm install
npm start
```

### Client Integration

See the `examples/oracle-integration.ts` file for a complete example of how to:

1. Initialize a pool with a Switchboard oracle feed
2. Deposit tokens to mint PASS/FAIL tokens
3. Check the current oracle status
4. Redeem tokens with dynamic pricing
5. Resolve the pool at maturity

## API Reference

The program exposes the following instructions:

- `InitPoolWithOracle` - Initialize a new pool with oracle integration
- `Deposit` - Deposit tokens to mint PASS/FAIL tokens
- `Withdraw` - Withdraw tokens with dynamic pricing based on oracle state
- `GetOracleStatus` - Get the current oracle status and price deviation
- `ResolvePoolWithOracle` - Resolve the pool using the oracle data

## Dependencies

- Solana Program: `1.17.0` or later
- Switchboard-v2: `0.30.4` or later
- Switchboard On-Demand: `0.3.8` or later

## Troubleshooting

### Solana Dependency Conflicts

If you encounter errors like the following when building the program:

```
error: failed to select a version for `solana-decode-error`.
```

Update the Cargo.toml file to use a specific version of solana-program that matches your local environment. For example:

```toml
solana-program = "=1.17.0"  # Use exact version
```

### Client Integration TypeScript Issues

If you encounter TypeScript errors with the borsh serialization:

1. Use the `@ts-ignore` directive for borsh serialization
2. Convert Uint8Array to Buffer before calling copy: `Buffer.from(buffer).copy(...)`
3. For Switchboard integration, use specific feed addresses instead of `fetchAggregators`

## Audit

The repository [README](https://github.com/solana-labs/solana-program-library#audits)
contains information about program audits.
