# AEON IPC protocol

## Transport and framing

- Transport: local Unix-domain stream socket.
- Encoding: UTF-8.
- Framing: one request line followed by one response line.
- Each connection is for one request/response exchange.
- The client must terminate the request with LF (\`\\n\`). CRLF is accepted.
- Empty frames, unterminated frames, invalid UTF-8, and oversized frames are rejected.
- Request payload limit: 64 bytes, excluding the line delimiter.
- Response payload limit: 65,536 bytes, excluding the line delimiter.

The daemon reads a bounded frame before parsing it. Malformed frames are not dispatched; the daemon closes the connection. A client should treat EOF before a complete response as a failed exchange.

## Requests

Commands are case-sensitive uppercase ASCII tokens with no arguments.

| Request | Response |
| --- | --- |
| \`PING\` | \`PONG\` |
| \`STATUS\` | JSON status object |
| \`CPUINFO\` | JSON CPU information object |
| \`GPUINFO\` | JSON GPU information object |
| \`DISKINFO\` | JSON array of disk information objects |

A well-formed uppercase token that is not supported receives \`UNKNOWN\`. Tokens containing whitespace, lowercase letters, embedded line breaks, or other non-token characters are malformed.

## Response shapes

- \`PING\`: the literal text \`PONG\`.
- \`STATUS\`: JSON object with \`disk\`, \`cpu_usage\`, \`cpu_temp\`, \`gpu\`, \`memory\`, and \`swap\` fields.
- \`memory\` and \`swap\`: objects containing \`total_bytes\`, \`used_bytes\`, and \`usage_percent\`. If swap is unavailable, its values are zero.
- \`CPUINFO\`: JSON object with CPU identity, topology, temperature, and usage fields.
- \`GPUINFO\`: JSON object with GPU identity, memory, temperature, and usage fields.
- \`DISKINFO\`: JSON array; each element contains \`name\`, \`mount_point\`, \`total_space\`, and \`available_space\`.
- Unknown well-formed command: the literal text \`UNKNOWN\`.

JSON payloads are emitted on one line. Clients should parse JSON by response type rather than depending on field order.

## Compatibility

The existing command names and successful response payloads are retained for Guardian. The protocol is intentionally kept small and local; version negotiation and multi-request sessions are not part of this contract.

## Examples

Request: \`PING\\n\`

Response: \`PONG\\n\`

Unknown request: \`FUTURE_CMD\\n\`

Response: \`UNKNOWN\\n\`

Malformed command tokens receive `ERROR`. Invalid frames are rejected by closing the connection without a response.
