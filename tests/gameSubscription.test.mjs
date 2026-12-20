import test from "node:test";
import assert from "node:assert/strict";
import { subscribeGame } from "../src/lib/gameSubscription.ts";

test("game subscription registers first and ignores a late startup response", async () => {
  const registration = Promise.withResolvers();
  const query = Promise.withResolvers();
  const received = [];
  let receive;
  let reads = 0;
  const sub = subscribeGame(
    (cb) => { receive = cb; return registration.promise; },
    () => { reads++; return query.promise; },
    (state) => received.push(state),
  );
  const loading = sub.refresh();
  assert.equal(reads, 0);
  registration.resolve(() => {});
  await Promise.resolve();
  assert.equal(reads, 1);
  receive({ inGame: true });
  query.resolve({ inGame: false });
  await loading;
  assert.deepEqual(received, [{ inGame: true }]);
  sub.close();
});

test("remount while registering removes the old listener exactly once", async () => {
  const registration = Promise.withResolvers();
  let receive;
  let removed = 0;
  const sub = subscribeGame(
    (cb) => { receive = cb; return registration.promise; },
    () => assert.fail("closed subscription read the game state"),
    () => assert.fail("closed subscription applied an update"),
  );
  const loading = sub.refresh();
  sub.close();
  sub.close();
  receive({});
  registration.resolve(() => removed++);
  await loading;
  assert.equal(removed, 1);
});

test("overlay receives timer ticks and a later match after the initial read", async () => {
  const received = [];
  let receive;
  const sub = subscribeGame(
    async (cb) => { receive = cb; return () => {}; },
    async () => ({ turnSecondsRemaining: 45 }),
    (state) => received.push(state.turnSecondsRemaining),
  );
  await sub.refresh();
  for (const remaining of [44, 43, 75]) receive({ turnSecondsRemaining: remaining });
  sub.close();
  receive({ turnSecondsRemaining: 74 });
  assert.deepEqual(received, [45, 44, 43, 75]);
});
