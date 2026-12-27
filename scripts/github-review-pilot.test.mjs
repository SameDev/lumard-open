import assert from "node:assert/strict";
import test from "node:test";
import { githubPullUrl } from "./github-review-pilot.mjs";

test("aceita apenas a URL exata de um PR no GitHub", () => {
  assert.equal(githubPullUrl("https://github.com/example/lumard/pull/42?tab=files"), "https://github.com/example/lumard/pull/42");
  for (const url of ["http://github.com/a/b/pull/1", "https://github.com.evil.test/a/b/pull/1", "https://github.com/a/b/issues/1", "https://github.com/a/b/pull/0", "https://user:pass@github.com/a/b/pull/1"]) assert.equal(githubPullUrl(url), null);
});
