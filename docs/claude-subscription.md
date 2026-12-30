# Use a Claude Subscription

With a Pro plan or a higher one, you can use your subscription instead of an API key. The rest of the [setup for contributors](contributors.md#setup) stays the same.

1. Run `claude setup-token` in your own terminal and sign in with the browser. The browser shows a code, which you paste back into the terminal. Only then does the terminal show the token. It starts with `sk-ant-oat`, appears only once, and is valid for a year. It may take two lines, so copy all of it.
2. Run `bash join claude-subscription`, which asks for it, or add it to the environment `donagent` as `DONAGENT_CLAUDE_TOKEN` by hand. Never give it to anyone else.
3. When you start a run, choose the agent `claude` and the provider `claude-subscription`.

## Limit the Use

A plan has no limit for a single run. The proxy therefore reads in each reply how much of the plan is left, and stops when any limit falls to `keep` percent, which defaults to 5 for contributions and 50 for Duty and signed reviews. Raise `keep` if you need Claude for yourself afterwards. The proxy never uses extra usage that costs more. It sends one request at a time, since only a reply tells what is left, so a run sends at least one request.

## What the Terms Allow

The [terms of Anthropic](https://code.claude.com/docs/en/legal-and-compliance) allow you to run an unmodified Claude Code with your own subscription, and Anthropic [provides a token for CI](https://code.claude.com/docs/en/authentication#generate-a-long-lived-token). They do not allow anyone to collect the credentials of others or to pass usage on. Use the token only in your own repository, for runs that you start. Claude Code gets a placeholder in the container, and the proxy of your run adds the real token. The terms do not mention such a setup, so use an API key if you are unsure.
