{{/*
The refusals: a value that cannot work is an error at render time, with a message that says what to change. Included once
by deployment.yaml.
*/}}
{{- define "foundya.validate" -}}
{{- $tag := default .Chart.AppVersion .Values.image.tag -}}
{{- if eq $tag "latest" -}}
{{- fail "image.tag: latest is refused; production runs fixed versions only" -}}
{{- end -}}
{{- if and .Values.image.digest (not (regexMatch "^sha256:[0-9a-f]{64}$" .Values.image.digest)) -}}
{{- fail "image.digest: must be sha256: and 64 hex digits, or empty" -}}
{{- end -}}
{{- if not .Values.config.instance -}}
{{- fail "config.instance: is required" -}}
{{- end -}}
{{- if not .Values.config.engines -}}
{{- fail "config.engines: needs at least one engine" -}}
{{- end -}}
{{- if hasKey .Values.config "auth" -}}
{{- fail "config.auth: foundya has no authentication any more (ADR 0005); delete the block, drop its token from secretEnv, and admit only your callers with networkPolicy" -}}
{{- end -}}
{{- if hasKey .Values "allowAnonymous" -}}
{{- fail "allowAnonymous: removed with config.auth; every caller that reaches the Service is served, so restrict it with networkPolicy" -}}
{{- end -}}
{{- if or (hasKey .Values.config "version") (hasKey .Values.config "listen") -}}
{{- fail "config.version and config.listen are written by the chart; set service.port to move the port" -}}
{{- end -}}
{{- range $i, $e := .Values.secretEnv -}}
{{- if not (and $e.name $e.secretName $e.key) -}}
{{- fail (printf "secretEnv[%d]: name, secretName and key are all required" $i) -}}
{{- end -}}
{{- if not (regexMatch "^[A-Z][A-Z0-9_]*$" $e.name) -}}
{{- fail (printf "secretEnv[%d].name: must be A-Z, 0-9 and _, as a ${NAME} reference needs" $i) -}}
{{- end -}}
{{- if has $e.name (list "HOST" "PORT") -}}
{{- fail (printf "secretEnv[%d].name: HOST and PORT are read by foundya itself; do not set them from a Secret" $i) -}}
{{- end -}}
{{- end -}}
{{- if .Values.autoscaling.enabled -}}
{{- if lt (int .Values.autoscaling.minReplicas) 1 -}}
{{- fail "autoscaling.minReplicas: must be at least 1" -}}
{{- end -}}
{{- if gt (int .Values.autoscaling.minReplicas) (int .Values.autoscaling.maxReplicas) -}}
{{- fail "autoscaling.maxReplicas: must not be below minReplicas" -}}
{{- end -}}
{{- if not (dig "requests" "cpu" "" .Values.resources) -}}
{{- fail "autoscaling.enabled: needs resources.requests.cpu, since a utilisation target is a share of the request" -}}
{{- end -}}
{{- end -}}
{{- if and .Values.podDisruptionBudget.enabled (le (int .Values.podDisruptionBudget.maxUnavailable) 0) -}}
{{- fail "podDisruptionBudget.maxUnavailable: must be at least 1, or the budget blocks every drain" -}}
{{- end -}}
{{- if and .Values.networkPolicy.enabled (not .Values.networkPolicy.allowFrom) -}}
{{- fail "networkPolicy.allowFrom: is required when networkPolicy.enabled (the default); an empty list would admit nobody. Name your callers, or set networkPolicy.enabled to false where something else holds the same lines" -}}
{{- end -}}
{{- end -}}
