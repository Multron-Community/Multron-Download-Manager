#!/usr/bin/env bash
set -u

image=${1:?usage: pull-image.sh <image> [attempts]}
attempts=${2:-5}

sources=("$image")
case "$image" in
  public.ecr.aws/docker/library/*)
    name=${image#public.ecr.aws/docker/library/}
    sources+=("mirror.gcr.io/library/$name" "docker.io/library/$name")
    ;;
  docker.io/library/*)
    name=${image#docker.io/library/}
    sources+=("mirror.gcr.io/library/$name" "public.ecr.aws/docker/library/$name")
    ;;
esac

if docker image inspect "$image" > /dev/null 2>&1; then
  echo "$image is already here"
  exit 0
fi

for attempt in $(seq 1 "$attempts"); do
  for source in "${sources[@]}"; do
    if out=$(docker pull -q "$source" 2>&1); then
      if [ "$source" != "$image" ]; then
        docker tag "$source" "$image"
        echo "::notice::Pulled $image from the mirror $source"
      else
        echo "Pulled $image"
      fi
      exit 0
    fi
    echo "::warning::Could not pull $source (attempt $attempt of $attempts): $(printf '%s' "$out" | tail -n 1)"
  done
  if [ "$attempt" -lt "$attempts" ]; then
    wait=$((attempt * 20 + RANDOM % 20))
    echo "Waiting ${wait}s before the next attempt"
    sleep "$wait"
  fi
done

echo "::error::Could not pull $image or any mirror of it after $attempts attempts. The registries may be limiting requests; re-run the job later."
exit 1
