## ADDED Requirements

### Requirement: Sign in with ChatGPT
After beta, a user without Codex SHALL be able to sign in with their ChatGPT plan, with separate credentials and revocation.

#### Scenario: Denied consent
- **WHEN** the user denies the sign-in
- **THEN** nothing is sent

### Requirement: Live audio mode
After beta, the user SHALL be able to stream audio and frames to a realtime provider with their own key, filtered and authorised like turn-based mode, with usage counted against the spend cap.

#### Scenario: Start while speaking
- **WHEN** the model knows the first step before the sentence ends
- **THEN** it may act before the user stops speaking
