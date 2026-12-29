// Which form fields src/seo/js/technical_signals.js counts as sensitive.
import assert from "node:assert/strict";
import test from "node:test";
import { run } from "./harness.mjs";

/** A field with the given attributes. */
function field(attrs) {
  return { getAttribute: (name) => attrs[name] ?? null };
}

/** `formSecurity` of a page whose only form holds `fields`. */
function formSecurity(fields, form = {}) {
  const root = { getAttribute: () => null, hasAttribute: () => false, attributes: [] };
  const element = {
    getAttribute: (name) => form[name] ?? null,
    querySelectorAll: () => fields.map(field),
  };
  const out = run("src/seo/js/technical_signals.js", {
    URL,
    location: new URL("https://x.test/"),
    navigator: {},
    performance: { getEntriesByType: () => [] },
    document: {
      documentElement: root,
      body: null,
      cookie: "",
      querySelector: () => null,
      querySelectorAll: (selector) => (selector === "form" ? [element] : []),
    },
  });
  return JSON.parse(out).formSecurity;
}

const sensitive = (attrs) => formSecurity([attrs]).getSensitiveForms === 1;

test("a keyword inside another word does not make a field sensitive", () => {
  for (const attrs of [
    { type: "text", name: "q", placeholder: "Hotel suchen" },
    { type: "text", name: "hotel" },
    { type: "text", name: "hotelName" },
    { type: "text", name: "q", placeholder: "Passau, Mailand, Postcards" },
    { type: "text", name: "passengers" },
    { type: "text", name: "compass" },
    { type: "text", name: "q", "aria-label": "Headphones and iPhone cases" },
    { type: "text", name: "acc-id" },
    { type: "text", name: "secretary" },
    { type: "text", name: "accounting" },
    { type: "text", name: "kontor" },
    { type: "submit", name: "login" },
  ]) {
    assert.equal(sensitive(attrs), false, JSON.stringify(attrs));
  }
});

test("a field that holds credentials, contact or payment data stays sensitive", () => {
  for (const attrs of [
    { type: "password" },
    { type: "email", name: "q" },
    { type: "TEL", name: "q" },
    { autocomplete: "shipping tel-national" },
    { autocomplete: "email" },
    { autocomplete: "section-pay cc-number" },
    { autocomplete: "one-time-code" },
    { autocomplete: "current-password" },
    { name: "tel" },
    { name: "tel_nr" },
    { name: "customerPhone" },
    { name: "userEmail2" },
    { name: "useremail" },
    { name: "emailaddress" },
    { name: "telefonnummer" },
    { name: "phonenumber" },
    { name: "cardnumber" },
    { name: "cc-number" },
    { name: "cc_exp" },
    { name: "IBANNumber" },
    { name: "kontonummer" },
    { name: "userpassword" },
    { name: "access_token" },
    { id: "login-name" },
    { name: "f1", placeholder: "E-Mail-Adresse" },
    { name: "f1", "aria-label": "Your phone" },
  ]) {
    assert.equal(sensitive(attrs), true, JSON.stringify(attrs));
  }
});

test("only a GET form with a sensitive field is counted", () => {
  const search = { type: "text", name: "q", placeholder: "Hotel suchen" };
  const none = { sensitiveForms: 0, insecureTransportForms: 0, getSensitiveForms: 0, passwordAutocompleteIssues: 0 };
  assert.deepEqual(formSecurity([search]), none);
  assert.deepEqual(formSecurity([search, { type: "tel" }]), { ...none, sensitiveForms: 1, getSensitiveForms: 1 });
  assert.deepEqual(formSecurity([{ type: "tel" }], { method: "POST" }), { ...none, sensitiveForms: 1 });
});
