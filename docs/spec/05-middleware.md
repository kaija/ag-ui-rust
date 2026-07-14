# AG-UI Protocol — Middleware

Source: https://docs.ag-ui.com/concepts/middleware

## What Is Middleware?

Middleware sits between agent execution and the event consumer, allowing you to:

1. **Transform events** — Modify or enhance events as they flow through
2. **Filter events** — Selectively allow or block certain events
3. **Add metadata** — Inject additional context or tracking information
4. **Handle errors** — Implement custom error recovery strategies
5. **Monitor execution** — Add logging, metrics, or debugging

## How It Works

Middleware forms a chain. Each middleware wraps the next, creating layers.
When an agent runs, the event stream flows through each middleware in sequence.

```typescript
import { AbstractAgent } from "@ag-ui/client"

const agent = new MyAgent()

// Middleware chain: logging → auth → filter → agent
agent.use(loggingMiddleware, authMiddleware, filterMiddleware)

await agent.runAgent()
```

> **Note:** Middleware added with `agent.use(...)` is applied in `runAgent()`.
> `connectAgent()` currently calls `connect()` directly and does not run middleware.

## Execution Order

```
→ middleware1
  → middleware2
    → middleware3
      → agent.run()
    ← events flow back through middleware3
  ← events flow back through middleware2
← events flow back through middleware1
```

Middleware executes **in the order it is added**. The first middleware receives
the original input and wraps all subsequent ones.

---

## Function-Based Middleware

For simple, stateless transformations:

```typescript
import { MiddlewareFunction } from "@ag-ui/client"
import { EventType } from "@ag-ui/core"

const prefixMiddleware: MiddlewareFunction = (input, next) => {
  return next.run(input).pipe(
    map(event => {
      if (
        event.type === EventType.TEXT_MESSAGE_CHUNK ||
        event.type === EventType.TEXT_MESSAGE_CONTENT
      ) {
        return { ...event, delta: `[AI]: ${event.delta}` }
      }
      return event
    })
  )
}

agent.use(prefixMiddleware)
```

## Class-Based Middleware

For scenarios requiring state or configuration:

```typescript
import { Middleware } from "@ag-ui/client"
import { Observable } from "rxjs"

class MetricsMiddleware extends Middleware {
  private eventCount = 0

  constructor(private metricsService: MetricsService) {
    super()
  }

  run(input: RunAgentInput, next: AbstractAgent): Observable<BaseEvent> {
    const startTime = Date.now()

    return this.runNext(input, next).pipe(
      tap(event => {
        this.eventCount++
        this.metricsService.recordEvent(event.type)
      }),
      finalize(() => {
        this.metricsService.recordDuration(Date.now() - startTime)
        this.metricsService.recordEventCount(this.eventCount)
      })
    )
  }
}

agent.use(new MetricsMiddleware(metricsService))
```

### Class Middleware Helper Methods

| Method | Description |
|--------|-------------|
| `runNext(input, next)` | Normalizes chunk events into full `TEXT_MESSAGE_*` / `TOOL_CALL_*` sequences |
| `runNextWithState(input, next)` | Also provides accumulated `messages` and `state` after each event |

---

## Built-In Middleware

### FilterToolCallsMiddleware

Filters emitted `TOOL_CALL_*` events based on allow/deny lists.

> **Note:** This filters emitted events only. It does NOT block tool execution
> in the upstream model/runtime.

```typescript
import { FilterToolCallsMiddleware } from "@ag-ui/client"

// Allow only specific tools
const allowedFilter = new FilterToolCallsMiddleware({
  allowedToolCalls: ["search", "calculate"]
})

// Or block specific tools
const blockedFilter = new FilterToolCallsMiddleware({
  disallowedToolCalls: ["delete", "modify"]
})

agent.use(allowedFilter)
```

---

## Common Middleware Patterns

### Logging

```typescript
const logMiddleware: MiddlewareFunction = (input, next) => {
  console.log("Agent run started", input.runId)
  return next.run(input).pipe(
    tap(event => console.log("Event:", event.type)),
  )
}
```

### Authentication (via forwardedProps)

```typescript
const authMiddleware: MiddlewareFunction = (input, next) => {
  const token = input.forwardedProps?.authToken
  if (!token || !isValidToken(token)) {
    return throwError(() => new Error("Unauthorized"))
  }
  return next.run(input)
}
```

### Rate Limiting

```typescript
const rateLimitMiddleware: MiddlewareFunction = (input, next) => {
  return timer(rateLimiter.getDelay()).pipe(
    switchMap(() => next.run(input))
  )
}
```

### Conditional Middleware

Apply middleware only under certain runtime conditions:

```typescript
const conditionalMiddleware: MiddlewareFunction = (input, next) => {
  if (input.forwardedProps?.debug === true) {
    return next.run(input).pipe(
      tap(event => console.debug(event))
    )
  }
  return next.run(input)
}
```

---

## Combining Middleware

```typescript
const logMiddleware: MiddlewareFunction = (input, next) => next.run(input)
const metricsMiddleware = new MetricsMiddleware(metricsService)
const filterMiddleware = new FilterToolCallsMiddleware({ allowedToolCalls: ["search"] })

agent.use(logMiddleware, metricsMiddleware, filterMiddleware)
```

---

## Best Practices

1. **Single responsibility** — each middleware should do one thing
2. **Handle errors gracefully** — use RxJS `catchError`
3. **Avoid blocking operations** — use async patterns for I/O
4. **Document side effects** — note if middleware modifies state
5. **Test independently** — write unit tests for each middleware
6. **Consider performance** — be mindful of per-event overhead
