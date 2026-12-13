# AI disclosure

Chilpa is heavily assisted by AI. The software design and the architecture are entirely human.

When I started [QBZ](https://github.com/vicrodh/qbz), it was for myself: I built it because the streaming service I used had no client for Linux, and although I admire Strawberry a lot (Chilpa takes several of its features as inspiration), I have a love/hate relationship with it, so I didn't want to use the web player, and I didn't want to fight with Strawberry's search either. First, I made a small CLI client based on the Python downloaders; then I turned it into an API; then I fell for the Rust hype (for the better) and decided to migrate the project to that language, all by hand, as a POC, as a hobby. When LLMs went mainstream, I dusted the project off, and that's when it saw the light: over its 9 months of life, it became the reference open-source streaming player. Its core was handwritten code and its evolution was AI-assisted; by the end, it was about half and half.

Chilpa is a refactor of QBZ. Its design and architecture come from there: the logic, the ADRs and, above all, the community's feedback. I make those decisions, and the agents write the code against them. It's built responsibly, with good practices, ADRs, SOLID and the workflows I use in my real job.

It is not a weekend project. Even with QBZ's codebase at hand, and although I could have, I didn't give the code to the agents and ask them to replicate it. Every part, including the ones that already worked in users' hands, has been continuously refactored, reviewed and tested. Like QBZ, Chilpa is software from the community, for the community, and it is kept going by feedback, issues and PRs.

I review the English and Spanish texts myself, and contributors have reviewed and corrected Traditional Chinese and German. The other translations are AI-made and have not been reviewed by a native speaker yet; corrections are welcome.

Contributions with AI help are welcome too; [CONTRIBUTING.md](../CONTRIBUTING.md) says how to disclose the models used.

Agents used: Opus, Fable, Astra, Sol, Kimi 3 and Neon. There is no fixed set of versions or amount of use; it changes with each agent's version and with the work, week to week and month to month.
