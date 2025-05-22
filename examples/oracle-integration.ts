import {
  Connection,
  Keypair,
  PublicKey,
  Transaction,
  SystemProgram,
  SYSVAR_RENT_PUBKEY,
  SYSVAR_CLOCK_PUBKEY,
  sendAndConfirmTransaction,
} from '@solana/web3.js';
import {
  TOKEN_PROGRAM_ID,
  createMint,
  createAccount,
  getAccount,
  getMint,
  mintTo,
  getOrCreateAssociatedTokenAccount,
  createApproveInstruction,
} from '@solana/spl-token';
import BN from 'bn.js';
import * as borsh from 'borsh';
import {  SwitchboardProgram } from '@switchboard-xyz/solana.js';

// Replace with your program ID
const PROGRAM_ID = new PublicKey('Your_Binary_Oracle_Pair_Program_ID_Here');

// Define our instruction schema
enum PoolInstructionType {
  InitPoolWithOracle = 4,  // This should match your instruction enum index
  ResolvePoolWithOracle = 5,
  GetOracleStatus = 6,
  Deposit = 1,
  Withdraw = 2,
}

// Define our instruction data layout
class InitOracleArgs {
  mint_end_slot: BN;
  resolution_unix_timestamp: BN;
  bump_seed: number;
  oracle_change_amount: number;

  constructor(props: {
    mint_end_slot: BN;
    resolution_unix_timestamp: BN;
    bump_seed: number;
    oracle_change_amount: number;
  }) {
    this.mint_end_slot = props.mint_end_slot;
    this.resolution_unix_timestamp = props.resolution_unix_timestamp;
    this.bump_seed = props.bump_seed;
    this.oracle_change_amount = props.oracle_change_amount;
  }
}

// Create serializable instruction data
function serializeInitOracleArgs(args: InitOracleArgs): Buffer {
  // Define schema inline to avoid type issues
  const schema = new Map([
    [
      InitOracleArgs,
      {
        kind: 'struct',
        fields: [
          ['mint_end_slot', 'u64'],
          ['resolution_unix_timestamp', 'i64'],
          ['bump_seed', 'u8'],
          ['oracle_change_amount', 'f64'],
        ],
      },
    ],
  ]);
  
  // @ts-ignore - Ignore type mismatch for borsh schema
  const buffer = borsh.serialize(schema, args);
  const instructionData = Buffer.alloc(buffer.length + 1);
  instructionData.writeUInt8(PoolInstructionType.InitPoolWithOracle, 0);
  // Convert Uint8Array to Buffer and copy it
  Buffer.from(buffer).copy(instructionData, 1);
  return instructionData;
}

// Serialize a regular instruction with just instruction type + u64 amount
function serializeAmountInstruction(instructionType: PoolInstructionType, amount: BN): Buffer {
  const instructionData = Buffer.alloc(9);
  instructionData.writeUInt8(instructionType, 0);
  const amountBuf = Buffer.alloc(8);
  amount.toBuffer('le', 8).copy(amountBuf);
  amountBuf.copy(instructionData, 1);
  return instructionData;
}

// Serialize instruction with just instruction type
function serializeBasicInstruction(instructionType: PoolInstructionType): Buffer {
  const instructionData = Buffer.alloc(1);
  instructionData.writeUInt8(instructionType, 0);
  return instructionData;
}

/**
 * Example demonstrating how to:
 * 1. Initialize a binary oracle pair pool using Switchboard oracle
 * 2. Check the oracle status
 * 3. Deposit tokens
 * 4. Redeem tokens with dynamic pricing based on oracle value
 * 5. Resolve the pool using final oracle value
 */
async function runOracleBasedPool() {
  // Connect to a Solana cluster
  const connection = new Connection('https://api.devnet.solana.com', 'confirmed');
  
  // Create wallet keypairs
  const user = Keypair.generate();
  
  // Fund the wallet
  const signature = await connection.requestAirdrop(user.publicKey, 2e9); // 2 SOL
  await connection.confirmTransaction(signature);
  
  console.log('User wallet funded:', user.publicKey.toBase58());
  
  // Create deposit token (would be USDC, SOL, etc. in real world)
  const depositTokenMint = await createMint(
    connection,
    user,
    user.publicKey,
    null,
    6 // 6 decimals like USDC
  );
  
  console.log('Created deposit token mint:', depositTokenMint.toBase58());
  
  // Create user token account for deposit token
  const userDepositAccount = await createAccount(
    connection,
    user,
    depositTokenMint,
    user.publicKey
  );
  
  // Mint some tokens to the user
  await mintTo(
    connection,
    user,
    depositTokenMint,
    userDepositAccount,
    user,
    1000000000 // 1000 tokens with 6 decimals
  );
  
  console.log('Minted deposit tokens to user');
  
  // Find program derived addresses
  const [poolAddress, bumpSeed] = await PublicKey.findProgramAddress(
    [Buffer.from('binary_oracle_pair')],
    PROGRAM_ID
  );
  
  const [poolAuthority] = await PublicKey.findProgramAddress(
    [poolAddress.toBuffer()],
    PROGRAM_ID
  );
  
  console.log('Pool address:', poolAddress.toBase58());
  console.log('Pool authority:', poolAuthority.toBase58());
  
  // Create token accounts for the pool
  const poolDepositAccount = await createAccount(
    connection,
    user,
    depositTokenMint,
    poolAuthority,
  );
  
  // Create pass and fail token mints
  const tokenPassMint = await createMint(
    connection,
    user,
    poolAuthority,
    null,
    6
  );
  
  const tokenFailMint = await createMint(
    connection,
    user,
    poolAuthority,
    null,
    6
  );
  
  console.log('Created Pass token mint:', tokenPassMint.toBase58());
  console.log('Created Fail token mint:', tokenFailMint.toBase58());
  
  // Create user accounts for pass and fail tokens
  const userPassAccount = await createAccount(
    connection,
    user,
    tokenPassMint,
    user.publicKey
  );
  
  const userFailAccount = await createAccount(
    connection,
    user,
    tokenFailMint,
    user.publicKey
  );
  
  console.log('Created user token accounts for pass and fail tokens');
  
  // Initialize Switchboard program
  const switchboardProgram = await SwitchboardProgram.load(
    'devnet',
    connection
  );
  
  // Find a SOL/USD feed on devnet
  // Note: In production, you'd use a specific aggregator address
  // Use a hardcoded feed address for SOL/USD instead of fetchAggregators
  const solUsdFeed = new PublicKey('GvDMxPzN1sCj7L26YDK2HnMRXEQmQ2aemov8YBtPS7vR'); // SOL/USD feed on devnet
  
  console.log('Using Switchboard oracle feed:', solUsdFeed.toBase58());
  
  // Initialize the pool with oracle parameters
  const currentSlot = await connection.getSlot();
  const currentTime = Math.floor(Date.now() / 1000);
  
  // Pool parameters
  const mintEndSlot = new BN(currentSlot + 100); // 100 slots for minting
  const resolutionTime = new BN(currentTime + 300); // Resolve in 5 minutes
  const targetPriceChange = 0.5; // Target is 0.5 SOL change (up = PASS wins, down = FAIL wins)
  
  const initArgs = new InitOracleArgs({
    mint_end_slot: mintEndSlot,
    resolution_unix_timestamp: resolutionTime,
    bump_seed: bumpSeed,
    oracle_change_amount: targetPriceChange,
  });
  
  const initTx = new Transaction().add({
    keys: [
      { pubkey: poolAddress, isSigner: false, isWritable: true },
      { pubkey: poolAuthority, isSigner: false, isWritable: false },
      { pubkey: solUsdFeed, isSigner: false, isWritable: false },
      { pubkey: depositTokenMint, isSigner: false, isWritable: false },
      { pubkey: poolDepositAccount, isSigner: false, isWritable: true },
      { pubkey: tokenPassMint, isSigner: false, isWritable: true },
      { pubkey: tokenFailMint, isSigner: false, isWritable: true },
      { pubkey: SYSVAR_RENT_PUBKEY, isSigner: false, isWritable: false },
      { pubkey: TOKEN_PROGRAM_ID, isSigner: false, isWritable: false },
      { pubkey: SYSVAR_CLOCK_PUBKEY, isSigner: false, isWritable: false },
    ],
    programId: PROGRAM_ID,
    data: serializeInitOracleArgs(initArgs),
  });
  
  await sendAndConfirmTransaction(connection, initTx, [user]);
  console.log('Pool initialized with oracle');
  
  // Check initial oracle status
  const checkStatusTx = new Transaction().add({
    keys: [
      { pubkey: poolAddress, isSigner: false, isWritable: false },
      { pubkey: solUsdFeed, isSigner: false, isWritable: false },
      { pubkey: SYSVAR_CLOCK_PUBKEY, isSigner: false, isWritable: false },
    ],
    programId: PROGRAM_ID,
    data: serializeBasicInstruction(PoolInstructionType.GetOracleStatus),
  });
  
  await sendAndConfirmTransaction(connection, checkStatusTx, [user]);
  console.log('Checked initial oracle status');
  
  // Deposit tokens to mint Pass and Fail tokens
  const depositAmount = new BN(100000000); // 100 tokens
  
  // Create approval for deposit
  const approveTx = new Transaction().add(
    createApproveInstruction(
      userDepositAccount,
      poolAuthority,
      user.publicKey,
      depositAmount.toNumber()
    )
  );
  
  await sendAndConfirmTransaction(connection, approveTx, [user]);
  
  // Deposit tokens
  const depositTx = new Transaction().add({
    keys: [
      { pubkey: poolAddress, isSigner: false, isWritable: false },
      { pubkey: poolAuthority, isSigner: false, isWritable: false },
      { pubkey: user.publicKey, isSigner: true, isWritable: false },
      { pubkey: userDepositAccount, isSigner: false, isWritable: true },
      { pubkey: poolDepositAccount, isSigner: false, isWritable: true },
      { pubkey: tokenPassMint, isSigner: false, isWritable: true },
      { pubkey: tokenFailMint, isSigner: false, isWritable: true },
      { pubkey: userPassAccount, isSigner: false, isWritable: true },
      { pubkey: userFailAccount, isSigner: false, isWritable: true },
      { pubkey: SYSVAR_CLOCK_PUBKEY, isSigner: false, isWritable: false },
      { pubkey: TOKEN_PROGRAM_ID, isSigner: false, isWritable: false },
    ],
    programId: PROGRAM_ID,
    data: serializeAmountInstruction(PoolInstructionType.Deposit, depositAmount),
  });
  
  await sendAndConfirmTransaction(connection, depositTx, [user]);
  console.log('Deposited tokens and received Pass and Fail tokens');
  
  // Check balances
  let passBalance = await getAccount(connection, userPassAccount);
  let failBalance = await getAccount(connection, userFailAccount);
  
  console.log('Pass token balance:', Number(passBalance.amount));
  console.log('Fail token balance:', Number(failBalance.amount));
  
  // In a real application, we would wait until after mint_end_slot
  console.log('Waiting until minting period ends...');
  
  // Simulate minting period ending by manually checking oracle status again
  console.log('Checking current oracle status during trading period');
  await sendAndConfirmTransaction(connection, checkStatusTx, [user]);
  
  // Example of redeeming some tokens with dynamic pricing
  const withdrawAmount = new BN(50000000); // 50 tokens
  
  // Approve Pass tokens for redeeming
  const approvePassTx = new Transaction().add(
    createApproveInstruction(
      userPassAccount,
      poolAuthority,
      user.publicKey,
      withdrawAmount.toNumber()
    )
  );
  
  await sendAndConfirmTransaction(connection, approvePassTx, [user]);
  
  // Withdraw/redeem Pass tokens with dynamic pricing
  const withdrawPassTx = new Transaction().add({
    keys: [
      { pubkey: poolAddress, isSigner: false, isWritable: false },
      { pubkey: poolAuthority, isSigner: false, isWritable: false },
      { pubkey: user.publicKey, isSigner: true, isWritable: false },
      { pubkey: poolDepositAccount, isSigner: false, isWritable: true },
      { pubkey: userPassAccount, isSigner: false, isWritable: true },
      { pubkey: userFailAccount, isSigner: false, isWritable: true },  // Not used but required
      { pubkey: tokenPassMint, isSigner: false, isWritable: true },
      { pubkey: tokenFailMint, isSigner: false, isWritable: true },    // Not used but required
      { pubkey: userDepositAccount, isSigner: false, isWritable: true },
      { pubkey: SYSVAR_CLOCK_PUBKEY, isSigner: false, isWritable: false },
      { pubkey: TOKEN_PROGRAM_ID, isSigner: false, isWritable: false },
      { pubkey: solUsdFeed, isSigner: false, isWritable: false },      // Oracle feed for dynamic pricing
    ],
    programId: PROGRAM_ID,
    data: serializeAmountInstruction(PoolInstructionType.Withdraw, withdrawAmount),
  });
  
  await sendAndConfirmTransaction(connection, withdrawPassTx, [user]);
  console.log('Redeemed Pass tokens with dynamic pricing');
  
  // Check balances after redemption
  passBalance = await getAccount(connection, userPassAccount);
  const depositBalance = await getAccount(connection, userDepositAccount);
  
  console.log('Pass token balance after redemption:', Number(passBalance.amount));
  console.log('Deposit token balance after redemption:', Number(depositBalance.amount));
  
  // In a real application, wait until the resolution time
  console.log('Waiting until resolution time...');
  
  // Resolve the pool using oracle data
  const resolveTx = new Transaction().add({
    keys: [
      { pubkey: poolAddress, isSigner: false, isWritable: true },
      { pubkey: poolAuthority, isSigner: false, isWritable: false },
      { pubkey: solUsdFeed, isSigner: false, isWritable: false },
      { pubkey: SYSVAR_CLOCK_PUBKEY, isSigner: false, isWritable: false },
    ],
    programId: PROGRAM_ID,
    data: serializeBasicInstruction(PoolInstructionType.ResolvePoolWithOracle),
  });
  
  // In a real application, this would fail if called before the resolution timestamp
  try {
    await sendAndConfirmTransaction(connection, resolveTx, [user]);
    console.log('Pool resolved with oracle');
  } catch (e) {
    console.log('Resolution failed (expected if resolution time not reached):', e);
  }
  
  // After resolution, tokens can be redeemed at full value if winning side
  console.log('Pool operation complete');
}

// Run the example
runOracleBasedPool().catch(err => {
  console.error(err);
}); 