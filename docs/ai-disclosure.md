# AI disclosure

**Is Chilpa a vibe-coded app?**

**Yes, it is.** When I started [QBZ](https://github.com/vicrodh/qbz), it was for myself: I built it because the streaming service I used had no client for Linux, and although I admire Strawberry a lot (Chilpa takes several of its features as inspiration), I have a love/hate relationship with it, so I didn't want to use the web player, and I didn't want to fight with Strawberry's search either. First, I made a small CLI client based on the Python downloaders; then I turned it into an API; then I fell for the Rust hype (for the better) and decided to migrate the project to that language, all by hand, as a POC, as a hobby. When LLMs went mainstream, I dusted the project off, and that's when it saw the light: over its 9 months of life, it became the reference open-source streaming player. Its core was handwritten code; its evolution was vibe-coded.

Chilpa, on the other hand, is 99% vibe-coded: it already had all the logic, the ADRs and, above all, the community's feedback. I have written no more than 200 lines of Chilpa's code, plus several unit tests; being optimistic, that's 1% of the code, and that's rounding up. So yes, Chilpa is a vibe-coded app. It's built responsibly, with good practices, ADRs, SOLID and the workflows I use in my real job.

It is not a weekend project. I could have handed QBZ's code to the agents and had everything ready in a couple of days, but the first release took no less than a month, because everything is written in a modular way and every module was reviewed with unit tests, with Sonar and by a human before being integrated into the app. Even so, for transparency, I have to say it: it's still vibe code.

If that's a problem for you, Chilpa is probably not for you.

Contributions with AI help are welcome too; [CONTRIBUTING.md](../CONTRIBUTING.md) says how to disclose the models used.
