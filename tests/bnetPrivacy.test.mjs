import test from "node:test";
import assert from "node:assert/strict";
import { accountLabel, accountFields, maskedAccountError } from "../src/lib/bnetPrivacy.ts";

const email = "synthetic@example.invalid";
const cn = { id: "a", createdAt: 1, region: "CN", displayName: "PlayerAlias", accountEmail: email, remark: email };
const us = { ...cn, id: "b", region: "US", displayName: email };

test("masked labels are stable across region switches and list reordering", () => {
  for (const accounts of [[cn, us], [us, cn]]) {
    assert.equal(accountLabel(cn, accounts, true), "账号 1");
    assert.equal(accountLabel(us, accounts, true), "账号 2");
    assert.equal(accountLabel(cn, accounts, false), "PlayerAlias");
  }
});

test("masked saves omit private fields and unmasked edits can clear remarks", () => {
  assert.deepEqual(accountFields(true, cn.displayName, cn.remark), { displayName: null, remark: null });
  assert.deepEqual(accountFields(false, cn.displayName, " "), { displayName: "PlayerAlias", remark: "" });
});

test("errors remain safe when masking is enabled after an operation", () => {
  for (const error of ["已存在相同邮箱", "权限不足", "Battle.net.exe", "unexpected"]) {
    assert.doesNotMatch(maskedAccountError(error + cn.displayName + email), /PlayerAlias|synthetic/);
  }
});
