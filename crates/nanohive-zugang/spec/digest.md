# The digest of a suggestion

A decision on a suggestion names the `digest` of what the person saw, so nobody
approves anything else. A client that shows suggestions computes it itself from
what it shows, and compares it with the `digest` nanohive gave: if they differ, it
must not offer a decision.

## How it is computed

1. Take from the suggestion, as `GET /channel-actions` gives it, exactly these
   members:

   | member | value |
   |---|---|
   | `channel`, `account`, `message` | text |
   | `about` | an object: `from` and `subject`, both text, and `reply_to`, text, only if the suggestion has it |
   | `action`, `description`, `effect` | text |
   | `fields` | an array, in the order given: objects of `name`, `label`, both text, and `value` |

   `id`, `digest`, `state`, `decided_by`, `reason` and `created_at` are not part of
   it, and neither is any member not named here. A `reply_to` that is missing is
   left out, never `null`.
2. Write it as [RFC 8785](https://www.rfc-editor.org/rfc/rfc8785) (JSON
   Canonicalization Scheme) says: no white space, the members of every object
   sorted by name, in UTF-8. Text stays as it is, without Unicode normalization.
3. The digest is the SHA-256 of these bytes, as 64 hexadecimal digits in lower case.

The `value` of a field is text, `true`, `false` or a number. A number is at most
2^53 - 1 either way and never needs an exponent; nanohive takes no other from an
agent. A whole number has no decimal point: `3`, never `3.0`.

## Vectors

`digest-vectors.json` is an array of examples. In each, `suggestion` has the members
above, `canonical` is the text of step 2 and `digest` the result of step 3. An
implementation must arrive at both for every example.

## When it changes

These steps do not change for the members above. If a suggestion ever gets another
member that a person has to see, the digest will cover it, the vectors will show it,
and a client that does not know it will find that the digests differ and must not
offer a decision.
