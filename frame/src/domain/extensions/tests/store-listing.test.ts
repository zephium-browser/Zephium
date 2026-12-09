import { describe, expect, it } from "vitest";
import { chromeStoreListingId, isChromeStoreListing } from "../store-listing";

const id = "aeblfdkhhhdcdjpifhhbdiojplfjncoa";

describe("Chrome Web Store entry point", () => {
  it("recognizes current and legacy listing URLs without trusting lookalike origins", () => {
    expect(
      isChromeStoreListing(`https://chromewebstore.google.com/detail/1password/${id}?hl=en`),
    ).toBe(true);
    expect(isChromeStoreListing(`https://chrome.google.com/webstore/detail/${id}`)).toBe(true);
    for (const url of [
      `http://chromewebstore.google.com/detail/${id}`,
      `https://chromewebstore.google.com.evil.test/detail/${id}`,
      `https://user@chromewebstore.google.com/detail/${id}`,
      `https://chromewebstore.google.com:8443/detail/${id}`,
      `https://chromewebstore.google.com/detail/${id.slice(1)}`,
    ]) {
      expect(isChromeStoreListing(url)).toBe(false);
    }
  });
});

it("names the listed extension", () => {
  expect(chromeStoreListingId(`https://chromewebstore.google.com/detail/name/${id}?hl=en`)).toBe(
    id,
  );
  expect(chromeStoreListingId("https://chromewebstore.google.com/")).toBeNull();
});

it("names the extension from a listing sub-page or a trailing slash", () => {
  expect(chromeStoreListingId(`https://chromewebstore.google.com/detail/name/${id}/reviews`)).toBe(
    id,
  );
  expect(chromeStoreListingId(`https://chrome.google.com/webstore/detail/${id}/`)).toBe(id);
  expect(chromeStoreListingId(`https://chromewebstore.google.com/detail/a/b/${id}`)).toBeNull();
  expect(
    chromeStoreListingId(`https://chromewebstore.google.com/detail/name/not-an-id`),
  ).toBeNull();
});
