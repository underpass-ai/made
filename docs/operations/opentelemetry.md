# Export traces with OpenTelemetry

The service can export traces to an OpenTelemetry collector over OTLP/gRPC.
Without an endpoint it exports nothing and writes only structured JSON logs to
stdout. Only traces use OTLP. Metrics stay on `/metrics` (Prometheus) on the
HTTP port, 8080 by default.

The official container image is built with `--features made/otel`, so no
rebuild is needed. From source, `make run-otel` builds the same feature.

## Variables

| Variable | Meaning |
| --- | --- |
| `MADE_OTLP_ENDPOINT` | OTLP/gRPC collector URL, for example `http://otel-collector:4317`. Unset or empty: no export. |
| `MADE_OTLP_TLS_CA_PATH` | PEM file with the CA that signed the collector certificate. |
| `MADE_OTLP_TLS_CERT_PATH` | PEM client certificate presented to the collector. |
| `MADE_OTLP_TLS_KEY_PATH` | PEM private key of that client certificate. |
| `MADE_OTLP_TLS_DOMAIN_NAME` | Optional server name to verify when it differs from the endpoint host. |

Set the CA, certificate and key together to enable mutual TLS. If one of the
three is missing, none is used. `MADE_OTLP_TLS_DOMAIN_NAME` only applies when
all three are set. Use an `https://` endpoint with mutual TLS. Unreadable PEM
files stop the exporter setup, so check the file paths first.

Never put credentials in logged attributes, and keep the collector reachable
under the network policy in use (the chart's `networkPolicy.egress.otlp` opens
port 4317 towards pods labelled `app.kubernetes.io/name: otel-collector`).

## Minimal example

A collector that accepts OTLP/gRPC and prints spans:

```yaml
# otel-collector.yaml
receivers:
  otlp:
    protocols:
      grpc: { endpoint: 0.0.0.0:4317 }
processors:
  batch: {}
exporters:
  debug:
    verbosity: detailed
service:
  pipelines:
    traces:
      receivers: [otlp]
      processors: [batch]
      exporters: [debug]
```

```yaml
# compose.yaml (service excerpt)
services:
  otel-collector:
    image: otel/opentelemetry-collector-contrib:0.140.0
    command: ["--config=/etc/otelcol/config.yaml"]
    volumes:
      - ./otel-collector.yaml:/etc/otelcol/config.yaml:ro
  made:
    image: ghcr.io/underpass-ai/made:<version>
    environment:
      MADE_OTLP_ENDPOINT: "http://otel-collector:4317"
      # plus the gRPC mTLS, authorization and store settings of your install
    depends_on: [otel-collector]
```

The service refuses to start serving until its authorization policy exists.
Bootstrap it once before the first start, then bring the stack up:

```bash
docker compose run --rm --no-deps made bootstrap-authorization \
  --policy-id <policy-id> --trusted-host-id <principal>
docker compose up -d
```

`tests/e2e/prepare-auth.sh` generates throwaway certificates for a local trial.
See [Compose smoke](compose-e2e.md) for the full service settings. After the
first ceremony, the collector log shows spans with `service.name` set by the
binary.

## Kubernetes

Set the chart values. An empty endpoint renders nothing.

```yaml
observability:
  otlp:
    endpoint: https://otel-collector.observability:4317
    tls:
      # optional: Secret with ca.crt, tls.crt and tls.key
      existingSecret: made-otlp-client-tls
      domainName: otel-collector
```

The chart sets `MADE_OTLP_ENDPOINT`. With `tls.existingSecret` it mounts the
Secret read-only at `/etc/made/otlp-tls` and sets the three path variables, plus
`MADE_OTLP_TLS_DOMAIN_NAME` when `domainName` is set. A Secret without an
endpoint is a render error. Do not also set `MADE_OTLP_ENDPOINT` in
`providerEnv`.

## NATS trace propagation

A message on the trigger subject may carry a W3C `traceparent` header.

- An inbound `traceparent` becomes the parent of the `nats.trigger.inbound`
  span, so the work joins the caller's trace.
- Messages the service publishes carry the `traceparent` of the current span
  context. When there is no current trace, a new one is created.

This behaviour is the expected one after
[#295](https://github.com/underpass-ai/made/issues/295). Earlier builds may not
link inbound and outbound messages as described.

## Reading the result

A missing trace does not prove that no event exists. The sealed event stream
stays the evidence; traces help correlate. See the
[observability runbook](observability-runbook.md).
