# Engine data and retention

Speech-to-text and reflexes run on the device. Nothing else is shared until the user picks an engine and consents. A remote task can disclose the final request, filtered focused-window images, element metadata, text read from the screen, clipboard text the user allowed and tool results. The current routes send text, tool results and still images, not microphone audio. Review the destination in [Settings](WORKFLOW.md#start-with-a-controlled-task) before turning on sharing.

[Live audio is planned, not available](../openspec/ROADMAP.md#later). The proposed OpenAI Realtime and Gemini Live routes require separate consent for microphone streaming, a visible provider indicator and spend accounting. Showing the selected service, account tier, destination and current terms before consent is a requirement for the planned setup wizard.

| Service | What to disclose |
|---|---|
| [ChatGPT plan](https://developers.openai.com/siwc/token-sharing-open-source) | Plan and workspace controls apply. The integration guide gives no universal deletion deadline. Show the applicable policy or mark duration unknown. |
| [OpenAI API](https://developers.openai.com/api/docs/guides/your-data) | Use store=false. Default abuse logs can retain content up to 30 days, longer for legal or safety reasons. Check project data controls. |
| [Claude API](https://privacy.claude.com/en/articles/7996866-how-long-do-you-store-my-organization-s-data) | Ordinarily deletes inputs and outputs within 30 days. Agreements, retained features, enforcement and legal obligations can change this. |
| [Gemini API](https://ai.google.dev/gemini-api/terms) | Paid services log requests and replies for a limited safety period. Unpaid use can include human review and product improvement depending on region. Show tier-specific limits or unknown duration. |
| OpenAI-compatible endpoint | The operator sets retention. Display the host and operator policy, flag unknown terms and require explicit consent. |

Stopping sharing prevents new uploads. Deleting local data cannot erase provider logs. Recheck terms per release and when switching endpoints. Keep task context in memory, disable local engine history and never include content or keys in automatic reports. No automatic telemetry.
