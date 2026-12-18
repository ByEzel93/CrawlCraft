#!/bin/sh
# Writes schema-org.txt: the names of schema.org's types (with the types above them) and
# properties, from the vocabulary's release file. Nothing else of it is kept.
#   ./make-schema-org.sh 30.1
set -eu
version="$1"
cd "$(dirname "$0")"
url="https://raw.githubusercontent.com/schemaorg/schemaorg/main/data/releases/$version/schemaorg-all-https.nt"
curl -sfL "$url" | awk -v version="$version" '
  function name(iri) { sub(/^<https:\/\/schema\.org\//, "", iri); sub(/>$/, "", iri); return iri }
  $1 !~ /^<https:\/\/schema\.org\// { next }
  $2 ~ /rdf-syntax-ns#type>$/ && $3 ~ /rdf-schema#Class>$/ { class[name($1)] = 1 }
  $2 ~ /rdf-syntax-ns#type>$/ && $3 ~ /rdf-syntax-ns#Property>$/ { print "P " name($1) }
  $2 ~ /rdf-schema#subClassOf>$/ && $3 ~ /^<https:\/\/schema\.org\// { above[name($1)] = above[name($1)] " " name($3) }
  END { for (c in class) print "C " c above[c]; print "# " version }
' | LC_ALL=C sort > schema-org.txt
