{{- define "foundya.fullname" -}}
{{- default .Release.Name .Values.fullnameOverride | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{- define "foundya.labels" -}}
app.kubernetes.io/name: foundya
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
helm.sh/chart: {{ printf "%s-%s" .Chart.Name .Chart.Version | replace "+" "_" }}
{{- end -}}

{{- define "foundya.selectorLabels" -}}
app.kubernetes.io/name: foundya
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end -}}

{{/* The image reference: repository:tag, and @digest when the digest is set. */}}
{{- define "foundya.image" -}}
{{- $tag := default .Chart.AppVersion .Values.image.tag -}}
{{- if .Values.image.digest -}}
{{- printf "%s:%s@%s" .Values.image.repository $tag .Values.image.digest -}}
{{- else -}}
{{- printf "%s:%s" .Values.image.repository $tag -}}
{{- end -}}
{{- end -}}

{{/* The configuration file. */}}
{{- define "foundya.config" -}}
{{- $c := deepCopy .Values.config -}}
{{- $_ := set $c "version" 1 -}}
{{- $_ := set $c "listen" (printf "0.0.0.0:%d" (int .Values.service.port)) -}}
{{- if not $c.public_url -}}
{{- $_ := set $c "public_url" (printf "http://%s.%s.svc:%d/mcp" (include "foundya.fullname" .) .Release.Namespace (int .Values.service.port)) -}}
{{- end -}}
{{- toYaml $c -}}
{{- end -}}
