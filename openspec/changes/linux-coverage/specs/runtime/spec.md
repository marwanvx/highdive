## ADDED Requirements

### Requirement: Doctor covers optional parts
Doctor SHALL check microphone, accessibility (desktop and browser), models, GPU and provider, tell disabled from broken, and offer to enable accessibility only with consent.

#### Scenario: No provider
- **WHEN** no provider is chosen and the microphone is missing
- **THEN** doctor reports the provider as disabled and gives a microphone fix
