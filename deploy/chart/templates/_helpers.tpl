{{- define "teserach.labels" -}}
app.kubernetes.io/part-of: teserach
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end }}

{{- define "teserach.apiImage" -}}
{{ .Values.api.image.name }}:{{ .Values.api.image.tag }}
{{- end }}

{{- define "teserach.workerImage" -}}
{{ .Values.worker.image.name }}:{{ .Values.worker.image.tag }}
{{- end }}

{{- define "teserach.securityContext" -}}
allowPrivilegeEscalation: false
readOnlyRootFilesystem: true
runAsNonRoot: true
runAsUser: 65532
runAsGroup: 65532
capabilities:
  drop: ["ALL"]
seccompProfile:
  type: RuntimeDefault
{{- end }}

{{- define "teserach.env" -}}
- name: DATABASE_URL
  valueFrom:
    secretKeyRef:
      name: {{ .Values.databaseSecret }}
      key: uri
- name: REDIS_PASSWORD
  valueFrom:
    secretKeyRef:
      name: {{ .Values.redisSecret }}
      key: password
- name: REDIS_URL
  value: redis://:$(REDIS_PASSWORD)@{{ .Values.redisHost }}:6379
- name: POD_NAME
  valueFrom:
    fieldRef:
      fieldPath: metadata.name
{{- end }}

{{- define "teserach.spread" -}}
topologySpreadConstraints:
  - maxSkew: 1
    topologyKey: kubernetes.io/hostname
    whenUnsatisfiable: ScheduleAnyway
    labelSelector:
      matchLabels:
        app.kubernetes.io/name: {{ .name }}
affinity:
  podAntiAffinity:
    preferredDuringSchedulingIgnoredDuringExecution:
      - weight: 100
        podAffinityTerm:
          topologyKey: kubernetes.io/hostname
          labelSelector:
            matchLabels:
              app.kubernetes.io/name: {{ .name }}
{{- end }}
