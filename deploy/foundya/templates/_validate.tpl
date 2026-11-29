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
{{- if not .Values.config.auth -}}
{{- fail "config.auth: is required; nothing is open by default" -}}
{{- end -}}
{{- if and .Values.config.auth.anonymous (not .Values.allowAnonymous) -}}
{{- fail "config.auth.anonymous: refused unless allowAnonymous is true, for a service no one outside the cluster can reach" -}}
{{- end -}}
{{- if and .Values.config.auth.anonymous .Values.config.auth.tokens -}}
{{- fail "config.auth: sets both tokens and anonymous" -}}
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
{{- if and .Values.networkPolicy.enabled (not .Values.networkPolicy.allowFrom) -}}
{{- fail "networkPolicy.allowFrom: is required when networkPolicy.enabled; an empty list would admit nobody" -}}
{{- end -}}
{{- if and .Values.podDisruptionBudget.enabled (le (int .Values.replicaCount) 1) -}}
{{- fail "podDisruptionBudget.enabled: needs replicaCount above 1, or it would block every drain" -}}
{{- end -}}
{{- end -}}
