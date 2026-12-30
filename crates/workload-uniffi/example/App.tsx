import { registerRootComponent } from "expo";
import { useEffect, useState } from "react";
import { Platform, ScrollView, Text } from "react-native";

import { run, type Spike } from "./spike";
import wasm from "./wasm";

const PART = /.{1,700}/gsu;

function App() {
  const [spike, setSpike] = useState<Spike>();
  const [failure, setFailure] = useState<string>();

  useEffect(() => {
    run(Platform.OS, wasm).then(setSpike, (error) => setFailure(String(error?.stack ?? error)));
  }, []);

  const json = spike && JSON.stringify(spike);
  useEffect(() => {
    json?.match(PART)?.forEach((part, index, parts) => {
      console.log(`WORKLOAD_SPIKE ${index + 1}/${parts.length} ${part}`);
    });
    if (failure) {
      console.log(`WORKLOAD_SPIKE_FAILED ${failure}`);
    }
  }, [json, failure]);

  return (
    <ScrollView contentContainerStyle={{ padding: 24, paddingTop: 64, gap: 12 }}>
      <Text style={{ fontSize: 20 }}>workload-uniffi on {Platform.OS}</Text>
      {failure && <Text>{failure}</Text>}
      {spike && (
        <>
          <Text>parse</Text>
          <Errors of={spike.parse.errors} />
          <Text>resolve</Text>
          <Errors of={spike.resolve.errors} />
          <Text>
            {spike.resolve.resolved?.weeks[0].days[0].exercises
              .map(({ exercise, setVariations }) => `${exercise.names}: ${setVariations[0].sets.length} sets`)
              .join("\n")}
          </Text>
          <Text>TypeError: {spike.typeError}</Text>
          <Text testID="spike" style={{ fontSize: 9 }}>
            {json}
          </Text>
        </>
      )}
    </ScrollView>
  );
}

function Errors({ of }: { of: Spike["parse"]["errors"] }) {
  return of.map(({ line, column, found, expected }) => (
    <Text key={`${line}:${column}`}>
      line {line}, column {column}: found "{found}", expected {expected}
    </Text>
  ));
}

registerRootComponent(App);
