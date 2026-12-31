# Sources of the Gemini 4 Live (`BidiGenerateContent`) fixtures

One JSON message per file, from Google's documents (read on 2026-12-28; nothing was run). `thinking.md` is the
Live API thinking guide and `bidi.md` the API reference, neither kept in this repository; comment lines are left out.

| file | source (file:lines) | note |
|---|---|---|
| client-setup.json | thinking.md:402-433 | the deeper-thinking example; the model and level differ |
| server-setup-complete.json | thinking.md:439-441 |  |
| client-audio.json | thinking.md:450-457 |  |
| server-audio.json | thinking.md:472-493 | "..." is not base64 |
| server-turn-complete.json | thinking.md:472-493 |  |
| server-filler.json | thinking.md:514-580 | "..." is not base64 |
| server-tool-call.json | thinking.md:514-580 |  |
| client-tool-response.json | thinking.md:514-580 |  |
| server-answer.json | thinking.md:514-580 | "..." is not base64 |
| client-turn.json | built from the field reference, bidi.md | no example in the documents |
| client-video.json | built from the field reference, bidi.md | no example in the documents |
| server-transcript-user.json | built from the field reference, bidi.md | no example in the documents |
| server-transcript-model.json | built from the field reference, bidi.md | no example in the documents |
| server-interrupted.json | built from the field reference, bidi.md | no example in the documents |
| server-tool-cancel.json | built from the field reference, bidi.md | no example in the documents |
| server-resumption.json | built from the field reference, bidi.md | no example in the documents |
| server-go-away.json | built from the field reference, bidi.md | no example in the documents |
| server-usage.json | built from the field reference, bidi.md | made-up counts |
