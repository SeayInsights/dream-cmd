# Dream Command

Dream Command is a read-only operator shell for viewing Dream Studio-derived command context.

Current foundation:

- Fixture-first development mode.
- Shared TypeScript contracts for future Dream Command facade routes.
- No direct SQLite access.
- No provider API calls.
- No approval submission, validation execution, MCP restart, terminal execution, or credential management.

Dream Studio remains canonical authority. Dream Command only consumes normalized facade payloads.
