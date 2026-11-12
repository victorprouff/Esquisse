---
title: "{{ replace .File.ContentBaseName "-" " " | title }}"
date: {{ .Date }}
description: ""
location: ""
tags: []
# cover: "photo-01.jpg"      # sinon la première photo (ordre alphabétique)
fediverse:
  tootId: ""                  # ID du pouet d'annonce : active les commentaires
# Titres et légendes par photo (facultatif)
# resources:
#   - src: "photo-01.jpg"
#     title: "Titre"
#     params:
#       caption: "Légende"
---
